use hikyaku::transfer::*;
use std::{
    fs, io::Write, os::windows::fs::OpenOptionsExt, path::PathBuf, sync::atomic::Ordering::Relaxed,
};
fn files(tag: &str) -> Job {
    let root = PathBuf::from("local").join(format!(
        "{}-{tag}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&root).unwrap();
    let src = root.join("source.bin");
    fs::write(&src, b"abc").unwrap();
    let dst = root.join("output");
    fs::create_dir(&dst).unwrap();
    Job {
        sources: vec![src],
        destination: dst,
        mode: Mode::Copy,
        conflict: Conflict::Skip,
        algorithm: "BLAKE3".into(),
        workers: 0,
        expected: String::new(),
    }
}
fn transfer(j: &Job) -> Vec<Entry> {
    let c = Control::default();
    run(j, &c).unwrap();
    let log = c.log.into_inner().unwrap();
    assert!(log.iter().all(|e| e.status != "Failed"), "{log:?}");
    log
}
#[test]
fn checksum_and_ads() {
    let j = files("ads");
    fs::write(
        j.sources[0].with_file_name("source.bin:Zone.Identifier"),
        b"[ZoneTransfer]\r\nZoneId=3",
    )
    .unwrap();
    let log = transfer(&j);
    assert_eq!(log[0].status, "Verified");
    assert_eq!(
        fs::read(j.destination.join("source.bin:Zone.Identifier")).unwrap(),
        b"[ZoneTransfer]\r\nZoneId=3"
    );
    assert_eq!(fs::read(&log[0].target).unwrap(), b"abc");
    assert_eq!(
        fs::metadata(&j.sources[0]).unwrap().modified().unwrap(),
        fs::metadata(&log[0].target).unwrap().modified().unwrap()
    );
}
#[test]
fn collisions() {
    let mut j = files("conflict");
    let dst = j.destination.join("source.bin");
    fs::write(&dst, b"original").unwrap();
    assert_eq!(transfer(&j)[0].status, "Skipped");
    j.conflict = Conflict::Both;
    assert_eq!(fs::read(&transfer(&j)[0].target).unwrap(), b"abc");
    assert_eq!(fs::read(&dst).unwrap(), b"original");
    j.conflict = Conflict::Newer;
    fs::File::options()
        .write(true)
        .open(&dst)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    let log = transfer(&j);
    assert_eq!(fs::read(&dst).unwrap(), b"abc");
    assert_eq!(
        fs::read(log[0].detail.strip_prefix("Previous version at ").unwrap()).unwrap(),
        b"original"
    );
}
#[test]
fn locked_source() {
    let j = files("busy");
    let _file = fs::File::options()
        .write(true)
        .share_mode(0)
        .open(&j.sources[0])
        .unwrap();
    let c = Control::default();
    run(&j, &c).unwrap();
    assert_eq!(c.failed.load(Relaxed), 1);
    assert!(!j.destination.join("source.bin").exists());
}
#[test]
fn stop_and_overlap() {
    let mut j = files("stop");
    let c = Control::default();
    c.cancel.store(true, Relaxed);
    assert!(run(&j, &c).is_err());
    assert_eq!(fs::read_dir(&j.destination).unwrap().count(), 0);
    j.sources = vec![j.destination.parent().unwrap().to_owned()];
    assert!(run(&j, &Control::default()).is_err());
}
#[test]
fn mismatch() {
    let mut j = files("mismatch");
    j.mode = Mode::Test;
    j.expected = "0".repeat(64);
    let c = Control::default();
    run(&j, &c).unwrap();
    assert_eq!(c.failed.load(Relaxed), 1);
    assert!(c.log.lock().unwrap()[0].detail.contains("mismatch"));
}
#[test]
fn safe_move() {
    let mut j = files("move");
    fs::write(j.sources[0].with_file_name("source.bin:sample"), b"test").unwrap();
    j.mode = Mode::Move;
    let log = transfer(&j);
    assert_eq!(
        fs::read(j.destination.join("source.bin:sample")).unwrap(),
        b"test"
    );
    assert_eq!(fs::read(&log[0].target).unwrap(), b"abc");
    assert!(!j.sources[0].exists());
}
#[test]
fn tree() {
    let mut j = files("tree");
    let src = j.sources[0].parent().unwrap().join("飛脚");
    fs::create_dir_all(src.join("empty")).unwrap();
    for i in 0..320 {
        fs::write(src.join(i.to_string()), vec![3u8; i * 35]).unwrap()
    }
    j.sources = vec![src];
    j.workers = 160;
    assert_eq!(transfer(&j).len(), 320);
    assert!(j.destination.join("飛脚/empty").is_dir());
}
#[test]
fn interrupted_move() {
    let mut j = files("interrupt");
    j.mode = Mode::Move;
    fs::File::options()
        .write(true)
        .open(&j.sources[0])
        .unwrap()
        .set_len(64 << 20)
        .unwrap();
    let c = Control::default();
    std::thread::scope(|s| {
        let worker = s.spawn(|| run(&j, &c));
        while c.bytes.load(Relaxed) == 0 && !worker.is_finished() {
            std::thread::yield_now();
        }
        c.pause.store(true, Relaxed);
        std::thread::sleep(std::time::Duration::from_millis(90));
        assert!(!worker.is_finished());
        c.cancel.store(true, Relaxed);
        assert!(worker.join().unwrap().is_err());
    });
    assert!(j.sources[0].is_file());
    assert!(!j.destination.join("source.bin").exists());
    assert!(fs::read_dir(&j.destination).unwrap().any(|p| {
        p.unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with("partial")
    }));
}
#[test]
fn concurrent_publish() {
    let j = files("race");
    std::thread::scope(|s| {
        let jobs = (0..8)
            .map(|_| {
                s.spawn(|| {
                    let c = Control::default();
                    run(&j, &c).unwrap();
                    c.complete.load(Relaxed)
                })
            })
            .collect::<Vec<_>>();
        assert_eq!(
            jobs.into_iter().map(|w| w.join().unwrap()).sum::<usize>(),
            1
        );
    });
    assert_eq!(fs::read(j.destination.join("source.bin")).unwrap(), b"abc");
}
#[test]
#[ignore]
fn throughput() {
    let mut j = files("speed");
    let mut f = fs::File::options()
        .append(true)
        .open(&j.sources[0])
        .unwrap();
    let mut b = vec![0; 1024 * 1024];
    let mut rng = blake3::Hasher::new().finalize_xof();
    for _ in 0..256 {
        rng.fill(&mut b);
        f.write_all(&b).unwrap()
    }
    f.sync_all().unwrap();
    drop(f);
    for alg in ["BLAKE3", "XXH3-128", "Off"] {
        j.algorithm = alg.into();
        j.conflict = Conflict::Both;
        let t = std::time::Instant::now();
        let log = transfer(&j);
        println!(
            "256 MiB {alg} {:.1} MiB/s ({:.3}s) {:?}",
            256. / t.elapsed().as_secs_f64(),
            t.elapsed().as_secs_f64(),
            log[0].status
        );
        assert_eq!(
            fs::read(&log[0].target).unwrap(),
            fs::read(&j.sources[0]).unwrap()
        );
    }
}
