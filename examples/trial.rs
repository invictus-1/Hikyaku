//! One transfer from the command line, for measuring and for tests in a test PC.
//! trial resume <records folder>: goes on with the newest open one. Ends with 3 if there is none.
//! trial explorer <source> <destination folder>: the same with Windows' own copying.
//! With HIKYAKU_PACE set it also says every half second what moved in it: bytes copied, read back, and files finished.
//! trial <copy|move|test> <source> <destination folder> [algorithm] [workers] [skip|both|newer] [bin|delete|keep] [records folder]
use hikyaku::transfer::*;
use std::{path::Path, sync::atomic::Ordering::Relaxed, time::Instant};
unsafe extern "C" {
    fn shell_benchmark(source: *const u16, dest: *const u16) -> i32;
}
fn explorer(source: &str, dest: &str) -> ! {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let start = Instant::now();
    // SAFETY: two zero-terminated paths.
    let result = unsafe { shell_benchmark(wide(source).as_ptr(), wide(dest).as_ptr()) };
    println!(
        "{}",
        serde_json::json!({ "seconds": start.elapsed().as_secs_f64(), "result": result })
    );
    std::process::exit(i32::from(result != 0));
}
fn pace(c: &Control, start: Instant, over: &std::sync::atomic::AtomicBool) {
    let now = || {
        let files = c.complete.load(Relaxed) + c.failed.load(Relaxed) + c.skipped.load(Relaxed);
        [c.bytes.load(Relaxed), c.checked.load(Relaxed), files as u64]
    };
    let mut before = now();
    while !over.load(Relaxed) {
        std::thread::sleep(std::time::Duration::from_millis(500));
        let new = now();
        let moved: [u64; 3] = std::array::from_fn(|i| new[i].saturating_sub(before[i]));
        println!(
            "{:6.1} s  copied {:7} MB  read back {:7} MB  files {:6}  {}",
            start.elapsed().as_secs_f64(),
            moved[0] / 1_000_000,
            moved[1] / 1_000_000,
            moved[2],
            c.current.lock().unwrap().1
        );
        before = new;
    }
}
fn main() {
    let a = std::env::args().collect::<Vec<_>>();
    if a[1] == "explorer" {
        explorer(&a[2], &a[3]);
    }
    if a[1] == "resume" {
        let dir = Path::new(&a[2]);
        let c = Control::default();
        // One that was cut before its plan was written has done nothing yet.
        let open = pending(dir).expect("records");
        let Some(open) = open.iter().find(|p| matches!(p, Pending::Ready { .. })) else {
            std::process::exit(3);
        };
        let result = resume(dir, open.id(), &c);
        let log = c.log.lock().unwrap();
        let problem = log.iter().find(|e| e.status == "Failed");
        let refused = result.is_err();
        let bad = refused || c.failed.load(Relaxed) > 0;
        // Torture throws away what is only printed, and has to say why one failed.
        if bad {
            eprintln!(
                "resumed: {:?} {:?}",
                result.err(),
                problem.map(|e| (&e.source, &e.detail))
            );
        }
        std::process::exit(i32::from(bad));
    }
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
    let over = std::sync::atomic::AtomicBool::new(false);
    let result = std::thread::scope(|s| {
        if std::env::var_os("HIKYAKU_PACE").is_some() {
            s.spawn(|| pace(&c, start, &over));
        }
        let result = match a.get(8) {
            Some(dir) => run_saved(&job, &c, Path::new(dir)),
            None => run(&job, &c),
        };
        over.store(true, Relaxed);
        result
    });
    let seconds = start.elapsed().as_secs_f64();
    let bytes = c.bytes.load(Relaxed);
    let refused = result.is_err();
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
        refused || c.failed.load(Relaxed) > 0 || c.is_stopped(),
    ));
}
