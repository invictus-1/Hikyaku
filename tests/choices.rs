use hikyaku::transfer::*;
use std::{
    fs,
    path::PathBuf,
    sync::atomic::Ordering::Relaxed,
    time::{SystemTime, UNIX_EPOCH},
};

fn fixture() -> (PathBuf, Job) {
    let root = PathBuf::from("local").join(format!(
        "choices-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let dest = root.join("out");
    fs::create_dir_all(&dest).unwrap();
    let source = root.join("source.txt");
    fs::write(&source, b"new source").unwrap();
    (
        root,
        Job {
            sources: vec![source],
            destination: dest,
            mode: Mode::Move,
            conflict: Conflict::Ask,
            algorithm: "BLAKE3".into(),
            workers: 0,
            expected: String::new(),
        },
    )
}
#[test]
fn automatic_cut_no_collision() {
    let (root, job) = fixture();
    let c = Control::default();
    run_interactive(&job, &c, &root.join("jobs"), &|_| {
        panic!("unnecessary prompt")
    })
    .unwrap();
    assert_eq!(c.complete.load(Relaxed), 1);
    assert_eq!(
        fs::read(job.destination.join("source.txt")).unwrap(),
        b"new source"
    );
    assert!(!job.sources[0].exists());
    let name = fs::read_dir(root)
        .unwrap()
        .flatten()
        .find(|p| p.file_name().to_string_lossy().ends_with("moved"))
        .unwrap();
    assert_eq!(fs::read(name.path()).unwrap(), b"new source");
}
#[test]
fn one_prompt_before_batch() {
    let (root, mut job) = fixture();
    let c = Control::default();
    for i in ["b", "c", "d"] {
        fs::write(root.join(i), b"incoming").unwrap();
        job.sources.push(root.join(i));
        if i != "d" {
            fs::write(job.destination.join(i), b"original").unwrap();
        }
    }
    run_interactive(&job, &c, &root.join("jobs"), &|rows| {
        assert_eq!(rows.len(), 2);
        assert!(!job.destination.join("d").exists());
        assert!(job.sources.iter().all(|s| s.exists()));
        Ok(Conflict::Both)
    })
    .unwrap();
    assert_eq!(c.complete.load(Relaxed), 4);
    assert_eq!(fs::read(job.destination.join("b")).unwrap(), b"original");
    assert_eq!(
        fs::read(job.destination.join("b (2)")).unwrap(),
        b"incoming"
    );
}
#[test]
fn cancel_or_skip_keeps_source() {
    for choice in [Conflict::Ask, Conflict::Skip] {
        let (root, job) = fixture();
        let c = Control::default();
        let dst = job.destination.join("source.txt");
        fs::write(&dst, b"old").unwrap();
        let r = run_interactive(&job, &c, &root.join("jobs"), &|_| Ok(choice.clone()));
        assert_eq!(r.is_err(), matches!(choice, Conflict::Ask));
        assert_eq!(fs::read(dst).unwrap(), b"old");
        assert_eq!(fs::read(&job.sources[0]).unwrap(), b"new source");
    }
}
#[test]
fn replace_preserves_both_versions() {
    let (root, job) = fixture();
    let c = Control::default();
    let dst = job.destination.join("source.txt");
    fs::write(&dst, b"old").unwrap();
    run_interactive(&job, &c, &root.join("jobs"), &|_| Ok(Conflict::Replace)).unwrap();
    assert_eq!(fs::read(&dst).unwrap(), b"new source");
    let saved = fs::read_dir(job.destination)
        .unwrap()
        .flatten()
        .find(|p| p.file_name().to_string_lossy().ends_with("previous"))
        .unwrap();
    assert_eq!(fs::read(saved.path()).unwrap(), b"old");
}
#[test]
fn reject_changes_after_review() {
    use std::io::Write;
    let (root, job) = fixture();
    let c = Control::default();
    let dst = job.destination.join("source.txt");
    fs::write(&dst, b"old").unwrap();
    run_interactive(&job, &c, &root.join("jobs"), &|_| {
        fs::File::options()
            .append(true)
            .open(&dst)?
            .write_all(b" changed")?;
        Ok(Conflict::Replace)
    })
    .unwrap();
    assert_eq!(c.failed.load(Relaxed), 1);
    assert_eq!(fs::read(&dst).unwrap(), b"old changed");
    assert!(job.sources[0].exists());
}
