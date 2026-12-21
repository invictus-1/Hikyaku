use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn pipeline_reuses_dirty_buffers_across_short_reads_and_errors() {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = PathBuf::from("local").join(format!("pipeline-{stamp}"));
    fs::create_dir_all(&root).unwrap();
    let src = root.join("source.bin");
    let out = root.join("copy.bin");
    let data: Vec<u8> = (0..(4096 * 5 + 17)).map(|i| (i % 223) as u8).collect();
    File::create_new(&src).unwrap().write_all(&data).unwrap();
    let mut input = File::open(&src).unwrap();
    let mut dst = File::create_new(&out).unwrap();
    let c = Control::default();
    let mut buf = [0xa5; 4096];
    let digest = pipeline(&mut input, Some(&mut dst), &mut buf, "BLAKE3", &c, &c.bytes).unwrap();
    dst.sync_all().unwrap();
    assert_eq!(digest, blake3::hash(&data).to_hex().as_str());
    assert_eq!(c.bytes.load(Relaxed), data.len() as u64);
    assert_eq!(fs::read(&out).unwrap(), data);
    dst.rewind().unwrap();
    assert_eq!(
        pipeline(&mut dst, None, &mut buf, "BLAKE3", &c, &c.checked).unwrap(),
        digest
    );
    assert_eq!(c.checked.load(Relaxed), data.len() as u64);
    // A write failure must wake the reader and release the borrowed block.
    input.rewind().unwrap();
    let mut readonly = File::open(&out).unwrap();
    assert!(
        pipeline(
            &mut input,
            Some(&mut readonly),
            &mut buf,
            "Off",
            &c,
            &c.bytes
        )
        .is_err()
    );
    assert_eq!(fs::read(&out).unwrap(), data);
    input.rewind().unwrap();
    assert_eq!(
        pipeline(&mut input, None, &mut buf, "BLAKE3", &c, &c.checked).unwrap(),
        digest
    );
}

#[test]
fn stop_during_review_blocks_late_choice() {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = PathBuf::from("local").join(format!("review-stop-{stamp}"));
    fs::create_dir_all("local").unwrap();
    fs::create_dir(&root).unwrap();
    let dest = root.join("out");
    fs::create_dir(&dest).unwrap();
    let src = root.join("example.txt");
    let target = dest.join("example.txt");
    File::create_new(&src)
        .unwrap()
        .write_all(b"incoming")
        .unwrap();
    File::create_new(&target)
        .unwrap()
        .write_all(b"original")
        .unwrap();
    let job = Job {
        sources: vec![src.clone()],
        destination: dest.clone(),
        mode: Mode::Copy,
        conflict: Conflict::Ask,
        algorithm: "BLAKE3".into(),
        workers: 1,
        expected: String::new(),
    };
    let c = Control::default();
    let jobs = root.join("jobs");
    let result = run_interactive(&job, &c, &jobs, &|rows| {
        assert_eq!(rows.len(), 1);
        c.stop();
        Ok(Conflict::Both)
    });
    assert!(c.is_stopped());
    assert_eq!(result.unwrap_err().to_string(), "Stopped");
    assert!(!jobs.try_exists().unwrap());
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 1);
    assert_eq!(fs::read(src).unwrap(), b"incoming");
    assert_eq!(fs::read(target).unwrap(), b"original");
}

#[test]
fn stop_wakes_every_waiter_and_ignores_late_resume() {
    let c = Control::default();
    c.set_paused(true);
    thread::scope(|s| {
        let workers: Vec<_> = (0..8).map(|_| s.spawn(|| c.checkpoint())).collect();
        let start = Instant::now();
        while *c.parked.lock().unwrap() < workers.len() && start.elapsed() < Duration::from_secs(5)
        {
            thread::yield_now();
        }
        let waiting = *c.parked.lock().unwrap();
        c.stop();
        c.set_paused(false);
        assert_eq!(waiting, workers.len());
        for worker in workers {
            assert_eq!(worker.join().unwrap().unwrap_err().to_string(), "Stopped");
        }
        assert!(c.checkpoint().is_err());
    });
}

#[test]
fn pause_copy_then_resume() {
    exercise(false);
}

#[test]
fn pause_readback_then_stop() {
    exercise(true);
}

fn exercise(stop_during_readback: bool) {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = PathBuf::from("local").join(format!("control-{stamp}"));
    fs::create_dir_all("local").unwrap();
    fs::create_dir(&root).unwrap();
    let dest = root.join("out");
    fs::create_dir(&dest).unwrap();
    let src = root.join("sample.bin");
    let target = dest.join("sample.bin");
    let jobs = root.join("jobs");
    let mut file = File::create_new(&src).unwrap();
    for i in 0..64 {
        file.write_all(&vec![i; 1 << 20]).unwrap();
    }
    drop(file);
    let job = Job {
        sources: vec![src.clone()],
        destination: dest.clone(),
        mode: Mode::Copy,
        conflict: Conflict::Skip,
        algorithm: "BLAKE3".into(),
        workers: if stop_during_readback { 0 } else { 1 },
        expected: String::new(),
    };
    let c = Control::profiled();
    let progress = if stop_during_readback {
        &c.checked
    } else {
        &c.bytes
    };
    thread::scope(|scope| {
        let worker = scope.spawn(|| run_saved(&job, &c, &jobs));
        while progress.load(Relaxed) == 0 && !worker.is_finished() {
            thread::yield_now();
        }
        let start = Instant::now();
        c.set_paused(true);
        while *c.parked.lock().unwrap() == 0
            && !worker.is_finished()
            && start.elapsed() < Duration::from_secs(5)
        {
            thread::yield_now();
        }
        let first_wait = start.elapsed();
        let parked = *c.parked.lock().unwrap();
        // A pipelined block may still be in flight when its reader parks.
        thread::sleep(Duration::from_millis(50));
        let before = progress.load(Relaxed);
        thread::sleep(Duration::from_millis(80));
        let after = progress.load(Relaxed);
        let published = target.try_exists();
        let wake = Instant::now();
        if stop_during_readback {
            c.stop();
        } else {
            c.set_paused(false);
        }
        let result = worker.join().unwrap();
        eprintln!(
            "pause to first waiter {first_wait:?}, wake through job return {:?}",
            wake.elapsed()
        );
        assert!(parked > 0 && before > 0);
        assert_eq!(before, after);
        assert!(!published.unwrap());
        if stop_during_readback {
            assert_eq!(result.unwrap_err().to_string(), "Stopped");
            assert!(!target.try_exists().unwrap());
            assert_eq!(pending(&jobs).unwrap().len(), 1);
            let part = fs::read_dir(&dest).unwrap().next().unwrap().unwrap().path();
            assert!(part.to_string_lossy().ends_with("partial"));
            assert_eq!(part.metadata().unwrap().len(), 64 << 20);
        } else {
            result.unwrap();
            assert_eq!(c.complete.load(Relaxed), 1);
            assert_eq!(c.checked.load(Relaxed), 64 << 20);
            let times = c.timings.as_ref().unwrap();
            for timer in [
                &times.setup_ns,
                &times.copy_ns,
                &times.flush_ns,
                &times.verify_ns,
            ] {
                assert!(timer.load(Relaxed) > 0);
            }
        }
    });
    let mut originals = File::open(src).unwrap();
    let mut copy = (!stop_during_readback).then(|| File::open(target).unwrap());
    let mut buf = vec![0; 1 << 20];
    for i in 0..64 {
        originals.read_exact(&mut buf).unwrap();
        assert!(buf.iter().all(|b| *b == i));
        if let Some(f) = &mut copy {
            f.read_exact(&mut buf).unwrap();
            assert!(buf.iter().all(|b| *b == i));
        }
    }
}
