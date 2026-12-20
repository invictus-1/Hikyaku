use hikyaku::transfer::*;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::Ordering::Relaxed,
    time::{SystemTime, UNIX_EPOCH},
};
fn job(root: &Path) -> Job {
    Job {
        sources: vec![root.join("data.bin")],
        destination: root.join("dest"),
        mode: Mode::Copy,
        conflict: Conflict::Skip,
        algorithm: "BLAKE3".into(),
        workers: 1,
        expected: String::new(),
    }
}
fn setup() -> PathBuf {
    let dir = PathBuf::from("local").join(format!(
        "recovery-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(dir.join("dest")).unwrap();
    let mut file = fs::File::create_new(dir.join("data.bin")).unwrap();
    for n in 0..32 {
        file.write_all(&vec![n; 1 << 20]).unwrap();
    }
    dir
}
fn name(dir: &Path) -> String {
    fs::read_dir(dir)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .file_name()
        .into_string()
        .unwrap()
}
fn interrupt(dir: &Path) -> String {
    let j = job(dir);
    let c = Control::default();
    let jobs = dir.join("jobs");
    std::thread::scope(|scope| {
        let worker = scope.spawn(|| run_saved(&j, &c, &jobs));
        while c.bytes.load(Relaxed) == 0 && !worker.is_finished() {
            std::thread::yield_now();
        }
        c.cancel.store(true, Relaxed);
        assert!(worker.join().unwrap().is_err());
    });
    assert_eq!(pending(&jobs).unwrap().len(), 1);
    name(&jobs)
}
#[test]
fn resume_after_stop() {
    let root = setup();
    let id = interrupt(&root);
    let c = Control::default();
    let part = root.join("dest").join(name(&root.join("dest")));
    let saved = part.metadata().unwrap().len();
    assert!(saved > 0);
    resume(&root.join("jobs"), &id, &c).unwrap();
    assert_eq!(c.reused.load(Relaxed), saved);
    assert_eq!(
        fs::read(root.join("dest/data.bin")).unwrap(),
        fs::read(root.join("data.bin")).unwrap()
    );
    assert!(pending(&root.join("jobs")).unwrap().is_empty());
    assert!(resume(&root.join("jobs"), &id, &Control::default()).is_err());
}
#[test]
fn damaged_prefix_is_never_published() {
    let root = setup();
    let id = interrupt(&root);
    let c = Control::default();
    let part = root.join("dest").join(name(&root.join("dest")));
    let mut changed = fs::read(&part).unwrap();
    changed[0] ^= 1;
    fs::copy(&part, root.join("unchanged-prefix")).unwrap();
    fs::File::options()
        .write(true)
        .open(&part)
        .unwrap()
        .write_all(&changed[..1])
        .unwrap();
    resume(&root.join("jobs"), &id, &c).unwrap();
    assert_eq!(c.failed.load(Relaxed), 1);
    assert!(
        c.log.lock().unwrap()[0]
            .detail
            .contains("Saved bytes differ")
    );
    assert_eq!(fs::read(part).unwrap(), changed);
    assert!(!root.join("dest/data.bin").exists());
}
#[test]
fn reject_changed_source_and_invalid_id() {
    let root = setup();
    let id = interrupt(&root);
    let c = Control::default();
    fs::File::options()
        .append(true)
        .open(root.join("data.bin"))
        .unwrap()
        .write_all(b"x")
        .unwrap();
    resume(&root.join("jobs"), &id, &c).unwrap();
    assert_eq!(c.failed.load(Relaxed), 1);
    assert!(!root.join("dest/data.bin").exists());
    assert!(resume(&root.join("jobs"), "../escape.job", &Control::default()).is_err());
}
#[test]
fn interrupted_journal_record_fails_closed() {
    let root = setup();
    let id = interrupt(&root);
    let jobs = root.join("jobs");
    fs::File::options()
        .append(true)
        .open(jobs.join(&id))
        .unwrap()
        .write_all(b"{")
        .unwrap();
    assert!(resume(&jobs, &id, &Control::default()).is_err());
    assert!(!root.join("dest/data.bin").exists());
}
#[test]
#[ignore = "requires permission to create NTFS hard links"]
fn hardlink_substitution_is_rejected() {
    let root = setup();
    let id = interrupt(&root);
    let c = Control::default();
    let part = root.join("dest").join(name(&root.join("dest")));
    fs::hard_link(&part, root.join("another-name")).unwrap();
    resume(&root.join("jobs"), &id, &c).unwrap();
    assert_eq!(c.failed.load(Relaxed), 1);
    assert!(!root.join("dest/data.bin").exists());
}
#[test]
fn completed_files_not_repeated() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = setup();
    let jobs = root.join("jobs");
    let mut j = job(&root);
    let second = root.join("other");
    fs::write(&second, b"remaining").unwrap();
    j.sources.push(second.clone());
    j.conflict = Conflict::Both;
    let lock = fs::File::options()
        .write(true)
        .share_mode(0)
        .open(&second)
        .unwrap();
    let c = Control::default();
    run_saved(&j, &c, &jobs).unwrap();
    drop(lock);
    assert_eq!(c.failed.load(Relaxed), 1);
    assert_eq!(c.complete.load(Relaxed), 1);
    let retry = Control::default();
    resume(&jobs, &name(&jobs), &retry).unwrap();
    assert_eq!(retry.count.load(Relaxed), 1);
    assert_eq!(retry.complete.load(Relaxed), 1);
    assert_eq!(fs::read_dir(root.join("dest")).unwrap().count(), 2);
}
#[test]
fn process_crash() {
    if let Some(dir) = std::env::var_os("HIKYAKU_TEST_CHILD") {
        let root = PathBuf::from(dir);
        let c = Control::default();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                run_saved(&job(&root), &c, &root.join("jobs")).unwrap();
            });
            while c.bytes.load(Relaxed) < 1 << 20 {
                std::thread::yield_now();
            }
            // This test child exits abruptly, without unwinding its worker.
            std::process::exit(73);
        });
    }
    let root = setup();
    let jobs = root.join("jobs");
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "process_crash"])
        .env("HIKYAKU_TEST_CHILD", &root)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(73));
    let c = Control::default();
    resume(&jobs, &name(&jobs), &c).unwrap();
    assert!(c.reused.load(Relaxed) > 0);
    assert_eq!(
        fs::read(root.join("dest/data.bin")).unwrap(),
        fs::read(root.join("data.bin")).unwrap()
    );
}
