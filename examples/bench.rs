//! Only accepts a fresh, empty destination below local/. Never replaces files.
use hikyaku::transfer::*;
use std::{os::windows::ffi::OsStrExt, path::Path, sync::atomic::Ordering::Relaxed, time::Instant};
unsafe extern "C" {
    fn shell_benchmark(source: *const u16, dest: *const u16) -> i32;
    fn disk_kind(path: *const u16) -> i32;
}
fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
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
    for p in [src, dest] {
        assert!(p.is_absolute() && p.canonicalize().unwrap().starts_with(&root));
    }
    assert!(dest.read_dir().unwrap().next().is_none());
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
