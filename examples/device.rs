//! Copy-only benchmark for the disposable folders made by tools/device_trial.py.
use hikyaku::transfer::*;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::Ordering::Relaxed,
    thread,
    time::{Duration, Instant},
};

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let root = PathBuf::from(&args[1]);
    let tag = root.file_name().unwrap().to_str().unwrap();
    let stamp = tag.strip_prefix("Hikyaku-trial-").unwrap();
    assert!(stamp.len() >= 12 && stamp.bytes().all(|v| v.is_ascii_digit()));
    assert!(root.is_absolute() && root.is_dir() && !root.is_symlink());
    let root = resolve_existing(&root).expect("Cannot verify trial root");
    let trial = &args[2];
    if trial == "--check" {
        assert_eq!(resolve_existing(&root).unwrap(), root);
        println!("Verified trial folder");
        return;
    }
    let local = PathBuf::from("local").canonicalize().unwrap();
    let input = local.join(tag).canonicalize().unwrap();
    assert!(input.parent() == Some(local.as_path()) && input != root);
    if trial == "--recheck" {
        check_records(&input.join("jobs"), &root);
        return;
    }
    assert!(
        !trial.is_empty()
            && trial
                .bytes()
                .all(|v| v.is_ascii_alphanumeric() || v == b'-')
    );
    let control = trial.starts_with("pause-");
    let src = input.join(if control { "large.bin" } else { "mixed" });
    assert!(src.canonicalize().unwrap() == src);
    let workers: usize = args[3].parse().unwrap();
    let dst = root.join(trial);
    fs::create_dir(&dst).unwrap();
    let job = Job {
        sources: vec![src],
        destination: dst.clone(),
        workers,
        conflict: Conflict::Skip,
        mode: Mode::Copy,
        algorithm: "BLAKE3".into(),
        expected: String::new(),
    };
    let jobs = input.join("jobs");
    let c = Control::profiled();
    let start = Instant::now();
    if control {
        // One serial worker gives an unambiguous point at which all writes are paused.
        assert_eq!(workers, 1);
        thread::scope(|scope| {
            let worker = scope.spawn(|| run_saved(&job, &c, &jobs));
            let wait_for = |condition: &dyn Fn() -> bool| {
                let now = Instant::now();
                while !condition()
                    && !worker.is_finished()
                    && now.elapsed() < Duration::from_secs(90)
                {
                    thread::yield_now();
                    if now.elapsed() > Duration::from_millis(10) {
                        thread::sleep(Duration::from_millis(1));
                    }
                }
                condition()
            };
            let writing = wait_for(&|| c.bytes.load(Relaxed) > 0);
            let request = Instant::now();
            c.set_paused(true);
            let parked = wait_for(&|| c.paused_threads() > 0);
            let pause_ms = request.elapsed().as_secs_f64() * 1e3;
            let bytes = c.bytes.load(Relaxed);
            thread::sleep(Duration::from_millis(120));
            let stable = c.bytes.load(Relaxed) == bytes;
            let resume = Instant::now();
            c.set_paused(false);
            let resumed = wait_for(&|| c.bytes.load(Relaxed) > bytes);
            let resume_ms = resume.elapsed().as_secs_f64() * 1e3;
            let stop = Instant::now();
            c.stop();
            let result = worker.join().unwrap();
            let stop_ms = stop.elapsed().as_secs_f64() * 1e3;
            assert!(writing && parked && stable && resumed);
            assert_eq!(result.unwrap_err().to_string(), "Stopped");
            assert!(!dst.join("large.bin").try_exists().unwrap());
            println!(
                "{}",
                serde_json::json!({"trial":trial,"pause_ms":pause_ms,
              "resume_to_next_write_ms":resume_ms,"stop_ms":stop_ms,"saved":c.bytes.load(Relaxed)})
            );
        });
    } else {
        run_saved(&job, &c, &jobs).unwrap();
        let seconds = start.elapsed().as_secs_f64();
        assert_eq!(
            c.failed.load(Relaxed) + c.skipped.load(Relaxed),
            0,
            "{:?}",
            c.log.lock().unwrap()
        );
        assert_eq!(c.checked.load(Relaxed), c.total.load(Relaxed));
        println!(
            "{}",
            serde_json::json!({"trial":trial,"requested":workers,"workers":c.workers.load(Relaxed),
            "seconds":seconds,"bytes":c.checked.load(Relaxed),"files":c.complete.load(Relaxed)})
        );
    }
}

// Only read complete records. Keep the stopped jobs and their partials intact.
fn check_records(jobs: &Path, root: &Path) {
    let pending = pending(jobs)
        .unwrap()
        .into_iter()
        .map(|row| {
            let Pending::Ready {
                id,
                job,
                recheck: false,
                ..
            } = row
            else {
                panic!("Unreadable pending trial");
            };
            assert_eq!(job.destination.parent(), Some(root));
            assert!(
                job.destination
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("pause-")
            );
            id
        })
        .collect::<Vec<_>>();
    assert_eq!(pending.len(), 3);
    let mut seen = std::collections::HashSet::new();
    for entry in fs::read_dir(jobs).unwrap() {
        let entry = entry.unwrap();
        assert!(entry.file_type().unwrap().is_file());
        let id = entry.file_name().into_string().unwrap();
        if pending.contains(&id) {
            continue;
        }
        let before = fs::read(entry.path()).unwrap();
        let c = Control::default();
        recheck(jobs, &id, &c).unwrap();
        assert_eq!(c.complete.load(Relaxed), 32);
        assert_eq!(c.failed.load(Relaxed), 0, "{:?}", c.log.lock().unwrap());
        for row in c.log.lock().unwrap().iter() {
            assert!(row.source.starts_with(root));
            assert_eq!(resolve_existing(&row.source).unwrap(), row.source);
            assert!(seen.insert(row.source.clone()));
        }
        assert_eq!(fs::read(entry.path()).unwrap(), before);
    }
    assert_eq!(seen.len(), 384);
    println!("384 distinct destinations passed BLAKE3 recheck. Three stopped jobs retained.");
}
