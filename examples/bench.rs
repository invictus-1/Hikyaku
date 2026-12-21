//! Only accepts empty destinations in local/ or a matching device trial.
use hikyaku::transfer::*;
use std::{os::windows::ffi::OsStrExt, path::Path, sync::atomic::Ordering::Relaxed, time::Instant};
unsafe extern "C" {
    fn shell_benchmark(source: *const u16, dest: *const u16) -> i32;
    fn disk_kind(path: *const u16) -> i32;
}
fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}
fn stamped(s: &str, prefix: &str) -> bool {
    s.strip_prefix(prefix)
        .is_some_and(|v| v.len() >= 12 && v.bytes().all(|b| b.is_ascii_digit()))
}

fn device_destination(src: &Path, dest: &Path, local: &Path) {
    let trial = dest.parent().unwrap().parent().unwrap();
    let label = trial.file_name().unwrap().to_str().unwrap();
    let batch = dest
        .parent()
        .unwrap()
        .file_name()
        .unwrap()
        .to_str()
        .unwrap();
    assert!(stamped(label, "Hikyaku-trial-") && stamped(batch, "compare-"));
    assert!(
        dest.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("run-")
    );
    let volume = resolve_existing(trial).unwrap();
    assert_eq!(volume.file_name(), trial.file_name());
    assert_eq!(unsafe { disk_kind(wide(trial).as_ptr()) }, 2);
    assert_eq!(trial.parent().unwrap().parent(), None);
    assert_eq!(
        resolve_existing(dest).unwrap(),
        volume.join(batch).join(dest.file_name().unwrap())
    );
    assert_eq!(
        src.canonicalize().unwrap(),
        local.join(label).join(batch).join("sample")
    );
}
// A matrix run has a separate, uniquely named pair of roots. Do not
// broaden the existing removable-drive or local-only entry points.
fn matrix_destination(src: &Path, dest: &Path, local: &Path) {
    let trial = dest.parent().unwrap();
    let label = trial.file_name().unwrap().to_str().unwrap();
    let case = src.file_name().unwrap().to_str().unwrap();
    let run = dest.file_name().unwrap().to_str().unwrap();
    assert!(stamped(label, "Hikyaku-matrix-"));
    assert!(matches!(case, "large" | "small" | "mixed"));
    assert!(run.starts_with("run-") && run.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
    let local_trial = local.join(label);
    assert_eq!(
        resolve_existing(src).unwrap(),
        local_trial.join("source").join(case)
    );
    let parent = resolve_existing(trial.parent().unwrap()).unwrap();
    assert_eq!(
        resolve_existing(dest).unwrap(),
        parent.join(label).join(run)
    );
    let ticket = std::fs::read(local_trial.join("ticket")).unwrap();
    assert_eq!(ticket.len(), 32);
    assert_eq!(std::fs::read(trial.join("ticket")).unwrap(), ticket);
}
fn main() {
    let args = std::env::args().collect::<Vec<_>>();
    if args.get(1).is_some_and(|a| a == "--storage") {
        for root in args.iter().skip(2) {
            let kind = unsafe { disk_kind(wide(Path::new(root)).as_ptr()) };
            println!("{root} {kind}");
        }
        return;
    }
    let (kind, src, dest) = (&args[1], Path::new(&args[2]), Path::new(&args[3]));
    let root = Path::new("local").canonicalize().unwrap();
    assert!(src.is_absolute() && dest.is_absolute());
    assert!(src.canonicalize().unwrap().starts_with(&root));
    if args.get(6).is_some_and(|v| v == "--device") {
        device_destination(src, dest, &root);
    } else if args.get(6).is_some_and(|v| v == "--matrix") {
        matrix_destination(src, dest, &root);
    } else {
        assert!(dest.canonicalize().unwrap().starts_with(&root));
    }
    assert!(dest.read_dir().unwrap().next().is_none());
    if kind == "--check-empty" {
        return;
    }
    let c = Control::profiled();
    let now = Instant::now();
    if kind == "shell" {
        let r = unsafe { shell_benchmark(wide(src).as_ptr(), wide(dest).as_ptr()) };
        assert_eq!(r, 0, "Shell operation failed {r:x}");
    } else {
        let job = Job {
            sources: vec![src.into()],
            destination: dest.into(),
            mode: Mode::Copy,
            conflict: if args.get(5).is_some_and(|s| s == "ask") {
                Conflict::Ask
            } else {
                Conflict::Skip
            },
            algorithm: kind.clone(),
            workers: args[4].parse().unwrap(),
            expected: String::new(),
        };
        run_saved(&job, &c, &root.join("benchmark-jobs")).unwrap();
        assert_eq!(
            c.failed.load(Relaxed) + c.skipped.load(Relaxed),
            0,
            "{:?}",
            c.log.lock().unwrap().iter().find(|e| e.status == "Failed")
        );
    }
    let t = now.elapsed().as_secs_f64();
    let mut result = serde_json::json!({"seconds":t,"workers":c.workers.load(Relaxed),"storage":unsafe{disk_kind(wide(src).as_ptr())}});
    if kind != "shell" {
        let timing = c.timings.as_ref().unwrap();
        result["phase_seconds"] = serde_json::json!({
            "setup": timing.setup_ns.load(Relaxed) as f64 / 1e9,
            "copy_workers": timing.copy_ns.load(Relaxed) as f64 / 1e9,
            "flush_workers": timing.flush_ns.load(Relaxed) as f64 / 1e9,
            "verify_workers": timing.verify_ns.load(Relaxed) as f64 / 1e9,
        });
    }
    println!("{result}");
}
