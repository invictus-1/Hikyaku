//! One transfer from the command line, for measuring and for tests in a test PC.
//! trial <copy|move|test> <source> <destination folder> [algorithm] [workers] [skip|both|newer] [bin|delete|keep] [records folder]
use hikyaku::transfer::*;
use std::{path::Path, sync::atomic::Ordering::Relaxed, time::Instant};
fn main() {
    let a = std::env::args().collect::<Vec<_>>();
    let word = |i: usize, or: &str| a.get(i).map_or(or, String::as_str).to_owned();
    let quoted = |s: String| format!("\"{s}\"");
    let job = Job {
        sources: vec![a[2].clone().into()],
        destination: a[3].clone().into(),
        mode: serde_json::from_str(&quoted(a[1].clone())).expect("copy, move or test"),
        algorithm: word(4, "BLAKE3"),
        workers: word(5, "0").parse().expect("a number"),
        conflict: serde_json::from_str(&quoted(word(6, "skip"))).expect("a way to handle files"),
        originals: serde_json::from_str(&quoted(word(7, "bin"))).expect("bin, delete or keep"),
        expected: String::new(),
    };
    let c = Control::profiled();
    let start = Instant::now();
    let result = match a.get(8) {
        Some(dir) => run_saved(&job, &c, Path::new(dir)),
        None => run(&job, &c),
    };
    let seconds = start.elapsed().as_secs_f64();
    let bytes = c.bytes.load(Relaxed);
    let t = c.timings.as_ref().expect("profiled");
    let ms = |v: &std::sync::atomic::AtomicU64| v.load(Relaxed) as f64 / 1e6;
    println!(
        "{}",
        serde_json::json!({
            "seconds": seconds, "gb_per_s": bytes as f64 / 1e9 / seconds, "files": c.complete.load(Relaxed),
            "failed": c.failed.load(Relaxed), "skipped": c.skipped.load(Relaxed),
            "error": result.err().map(|e| e.to_string()),
            "thread_ms": {"setup": ms(&t.setup_ns), "copy": ms(&t.copy_ns), "flush": ms(&t.flush_ns), "verify": ms(&t.verify_ns)},
            "farewell": *c.farewell.lock().unwrap(),
            "first_problem": c.log.lock().unwrap().iter().find(|e| e.status == "Failed").map(|e| format!("{}: {}", e.source.display(), e.detail)),
        })
    );
    std::process::exit(i32::from(
        c.failed.load(Relaxed) > 0 || c.is_stopped(),
    ));
}
