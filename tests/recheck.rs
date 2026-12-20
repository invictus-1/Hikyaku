use hikyaku::transfer::*;
use std::{
    fs,
    io::Write,
    path::PathBuf,
    sync::atomic::Ordering::Relaxed,
    time::{SystemTime, UNIX_EPOCH},
};

fn fixture() -> (PathBuf, Job) {
    let dir = PathBuf::from("local").join(format!(
        "recheck-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let dest = dir.join("dest");
    fs::create_dir(&dest).unwrap();
    let file = dir.join("sample.txt");
    fs::File::create_new(&file)
        .unwrap()
        .write_all(b"first")
        .unwrap();
    (
        dir.join("jobs"),
        Job {
            sources: vec![file],
            destination: dest,
            mode: Mode::Copy,
            algorithm: "BLAKE3".into(),
            conflict: Conflict::Skip,
            workers: 1,
            expected: String::new(),
        },
    )
}

#[test]
fn copy_recheck_is_read_only_and_detects_stream_changes() {
    let (jobs, job) = fixture();
    fs::File::create_new(job.sources[0].with_file_name("sample.txt:marker"))
        .unwrap()
        .write_all(b"marker")
        .unwrap();
    let c = Control::default();
    run_saved(&job, &c, &jobs).unwrap();
    assert_eq!(c.complete.load(Relaxed), 1);
    assert!(pending(&jobs).unwrap().is_empty());
    let rows = history(&jobs).unwrap();
    let Pending::Ready {
        id, recheck: true, ..
    } = &rows[0]
    else {
        panic!("Missing completed job")
    };
    let record = jobs.join(id);
    let before = fs::read(&record).unwrap();
    assert!(resume(&jobs, id, &Control::default()).is_err());
    let audit = Control::default();
    recheck(&jobs, id, &audit).unwrap();
    assert_eq!(
        audit.complete.load(Relaxed),
        1,
        "{:?}",
        audit.log.lock().unwrap()
    );
    let marker = job.destination.join("sample.txt:marker");
    fs::File::options()
        .append(true)
        .open(&marker)
        .unwrap()
        .write_all(b"!")
        .unwrap();
    let changed = Control::default();
    recheck(&jobs, id, &changed).unwrap();
    assert_eq!(changed.failed.load(Relaxed), 1);
    assert!(changed.log.lock().unwrap()[0].detail.contains("mismatch"));
    assert_eq!(fs::read(&marker).unwrap(), b"marker!");
    assert_eq!(fs::read(&record).unwrap(), before);
    assert_eq!(
        fs::read(job.destination.join("sample.txt")).unwrap(),
        b"first"
    );
    assert_eq!(fs::read(&job.sources[0]).unwrap(), b"first");
}
#[test]
fn no_recheck_for_unverified_or_invalid_records() {
    let (jobs, mut job) = fixture();
    job.algorithm = "Off".into();
    run_saved(&job, &Control::default(), &jobs).unwrap();
    assert!(history(&jobs).unwrap().is_empty());
    assert!(recheck(&jobs, "../1.job", &Control::default()).is_err());
    let file = fs::read_dir(&jobs).unwrap().next().unwrap().unwrap();
    let name = file.file_name().to_string_lossy().into_owned();
    assert!(recheck(&jobs, &name, &Control::default()).is_err());
    fs::File::options()
        .append(true)
        .open(file.path())
        .unwrap()
        .write_all(b"truncated")
        .unwrap();
    assert!(recheck(&jobs, &name, &Control::default()).is_err());
    assert!(matches!(
        &history(&jobs).unwrap()[0],
        Pending::Unavailable { .. }
    ));
}
