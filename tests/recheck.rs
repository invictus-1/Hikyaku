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
fn unresolved_destination_never_starts_a_transfer() {
    let (jobs, mut job) = fixture();
    job.destination.push("unavailable");
    let c = Control::default();
    let err = run_saved(&job, &c, &jobs).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
    assert!(err.to_string().contains("No transfer started"));
    assert!(!jobs.try_exists().unwrap());
    assert!(!job.destination.try_exists().unwrap());
    assert_eq!(c.bytes.load(Relaxed), 0);
    assert_eq!(fs::read(&job.sources[0]).unwrap(), b"first");
}

#[test]
fn verify_multiple_streams_including_empty_and_unicode() {
    let (jobs, job) = fixture();
    let streams: [(&str, &[u8]); 4] = [
        ("Zone.Identifier", b"[ZoneTransfer]\r\nZoneId=3"),
        ("empty", b""),
        ("注記", b"note"),
        ("extra", &[0x5a; 8193]),
    ];
    for (name, data) in streams {
        let src = job.sources[0].with_file_name(format!("sample.txt:{name}"));
        fs::File::create_new(src).unwrap().write_all(data).unwrap();
    }
    let c = Control::default();
    run_saved(&job, &c, &jobs).unwrap();
    assert_eq!(c.complete.load(Relaxed), 1);
    for (name, data) in streams {
        let dst = job.destination.join(format!("sample.txt:{name}"));
        assert_eq!(fs::read(dst).unwrap(), data);
    }
    let Pending::Ready {
        id, recheck: true, ..
    } = history(&jobs).unwrap().remove(0)
    else {
        panic!("Missing verified stream record")
    };
    let checked = Control::default();
    recheck(&jobs, &id, &checked).unwrap();
    assert_eq!(checked.failed.load(Relaxed), 0);
    assert_eq!(checked.complete.load(Relaxed), 1);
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
fn numbered_copy_rechecks_the_actual_published_name() {
    let (jobs, mut job) = fixture();
    job.conflict = Conflict::Both;
    let existing = job.destination.join("sample.txt");
    fs::File::create_new(&existing)
        .unwrap()
        .write_all(b"older")
        .unwrap();
    let c = Control::default();
    run_saved(&job, &c, &jobs).unwrap();
    assert_eq!(c.complete.load(Relaxed), 1);
    let rows = history(&jobs).unwrap();
    let Pending::Ready { id, .. } = &rows[0] else {
        panic!("missing saved copy")
    };
    let check = Control::default();
    recheck(&jobs, id, &check).unwrap();
    assert_eq!(check.complete.load(Relaxed), 1);
    let log = check.log.lock().unwrap();
    assert_eq!(log[0].source.file_name().unwrap(), "sample (2).txt");
    assert_eq!(fs::read(&log[0].source).unwrap(), b"first");
    assert_eq!(fs::read(existing).unwrap(), b"older");
}
#[test]
fn resume_stops_before_writing_when_a_completed_copy_changes() {
    use std::os::windows::fs::OpenOptionsExt;
    let (jobs, mut job) = fixture();
    let second = job.sources[0].with_file_name("remaining.txt");
    let mut lock = fs::File::options()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(&second)
        .unwrap();
    lock.write_all(b"next").unwrap();
    job.sources.push(second.clone());
    let c = Control::default();
    run_saved(&job, &c, &jobs).unwrap();
    drop(lock);
    assert_eq!(c.complete.load(Relaxed), 1);
    assert_eq!(c.failed.load(Relaxed), 1);
    let records = pending(&jobs).unwrap();
    let Pending::Ready { id, .. } = &records[0] else {
        panic!("expected interrupted copy")
    };
    let before = fs::read(jobs.join(id)).unwrap();
    let completed = job.destination.join("sample.txt");
    // The original is preserved. Append a stream to the copy to model
    // a change that leaves its primary stream and length intact.
    let extra = completed.with_file_name("sample.txt:later");
    fs::File::create_new(&extra)
        .unwrap()
        .write_all(b"added")
        .unwrap();
    let retry = Control::default();
    let err = resume(&jobs, id, &retry).unwrap_err();
    assert!(err.to_string().contains("Named streams changed"), "{err}");
    assert_eq!(retry.failed.load(Relaxed), 1);
    assert_eq!(retry.bytes.load(Relaxed), 0);
    assert_eq!(fs::read(jobs.join(id)).unwrap(), before);
    assert!(!job.destination.join("remaining.txt").exists());
    assert_eq!(fs::read(&extra).unwrap(), b"added");
    assert_eq!(fs::read(&completed).unwrap(), b"first");
    assert_eq!(fs::read(second).unwrap(), b"next");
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

#[test]
fn history_pages_survive_locked_and_damaged_records() {
    use std::os::windows::fs::OpenOptionsExt;
    let (jobs, mut job) = fixture();
    let root = jobs.parent().unwrap();
    // Include a real interrupted job older than every closed page.
    let lock = fs::File::options()
        .read(true)
        .share_mode(0)
        .open(&job.sources[0])
        .unwrap();
    let stopped = Control::default();
    run_saved(&job, &stopped, &jobs).unwrap();
    drop(lock);
    assert_eq!(stopped.failed.load(Relaxed), 1);
    let interrupted = pending(&jobs).unwrap()[0].id().to_owned();
    let mut verified = vec![];
    for i in 0..13 {
        job.destination = root.join(format!("output-{i}"));
        fs::create_dir(&job.destination).unwrap();
        job.algorithm = if i == 7 { "Off" } else { "BLAKE3" }.into();
        let c = Control::default();
        run_saved(&job, &c, &jobs).unwrap();
        assert_eq!(c.complete.load(Relaxed), 1);
        if i != 7 {
            verified.push(history(&jobs).unwrap()[0].id().to_owned());
        }
    }
    verified.reverse();
    let snapshot = |id: &str| fs::read(jobs.join(id)).unwrap();
    let intact: Vec<_> = verified.iter().map(|id| snapshot(id)).collect();
    let locked_id = &verified[2];
    let busy = fs::File::options()
        .read(true)
        .share_mode(0)
        .open(jobs.join(locked_id))
        .unwrap();
    let broken = "9999999999999999999-2.job";
    fs::File::create_new(jobs.join(broken))
        .unwrap()
        .write_all(b"incomplete")
        .unwrap();
    let first = history_page(&jobs, None).unwrap();
    for id in [broken, locked_id.as_str()] {
        assert!(
            first
                .jobs
                .iter()
                .any(|r| r.id() == id && matches!(r, Pending::Unavailable { .. }))
        );
    }
    assert!(
        first
            .jobs
            .iter()
            .any(|r| r.id() == interrupted && matches!(r, Pending::Ready { recheck: false, .. }))
    );
    assert_eq!(first.older.as_ref(), Some(&verified[5]));
    drop(busy);
    let mut cursor = None;
    let mut ids = vec![];
    for count in [5, 5, 2] {
        let page = history_page(&jobs, cursor.as_deref()).unwrap();
        if cursor.is_some() {
            assert!(
                page.jobs
                    .iter()
                    .all(|r| matches!(r, Pending::Ready { recheck: true, .. }))
            );
        }
        let fresh: Vec<_> = page
            .jobs
            .iter()
            .filter(|r| matches!(r, Pending::Ready { recheck: true, .. }))
            .map(|r| r.id().to_owned())
            .collect();
        assert_eq!(fresh.len(), count);
        ids.extend(fresh);
        cursor = page.older;
    }
    assert!(cursor.is_none());
    assert_eq!(ids, verified);
    assert!(history_page(&jobs, Some("../invalid.job")).is_err());
    let audit = Control::default();
    recheck(&jobs, ids.last().unwrap(), &audit).unwrap();
    assert_eq!(audit.complete.load(Relaxed), 1);
    assert_eq!(
        verified.iter().map(|id| snapshot(id)).collect::<Vec<_>>(),
        intact
    );
    assert_eq!(snapshot(broken), b"incomplete");
}

#[test]
fn recovery_requires_the_exact_reviewed_record_before_dispatch() {
    use std::os::windows::fs::OpenOptionsExt;
    let (jobs, mut job) = fixture();
    let blocked = job.sources[0].with_file_name("wait.txt");
    let mut lock = fs::File::options()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(&blocked)
        .unwrap();
    lock.write_all(b"hold").unwrap();
    job.sources.push(blocked);
    run_saved(&job, &Control::default(), &jobs).unwrap();
    drop(lock);
    let rows = history_page(&jobs, None).unwrap();
    let Pending::Ready {
        id,
        revision,
        inspectable: true,
        ..
    } = &rows.jobs[0]
    else {
        panic!("missing job")
    };
    let record = jobs.join(id);
    let original = fs::read(&record).unwrap();
    assert_eq!(revision, &blake3::hash(&original).to_hex().to_string());
    let check = Control::default();
    reviewed_action(&jobs, id, revision, RecoveryAction::Inspect, &check).unwrap();
    assert_eq!(check.complete.load(Relaxed), 1);
    // Construct a second well-formed record containing the same plan but only
    // the header, as though another window had read it before the first copy.
    let header = original.split_inclusive(|b| *b == b'\n').next().unwrap();
    let stale = blake3::hash(header).to_hex().to_string();
    for action in [RecoveryAction::Inspect, RecoveryAction::Resume] {
        let c = Control::default();
        let err = reviewed_action(&jobs, id, &stale, action, &c).unwrap_err();
        assert!(err.to_string().contains("record changed"));
        assert_eq!(c.bytes.load(Relaxed), 0);
        assert_eq!(c.complete.load(Relaxed), 0);
        assert_eq!(fs::read(&record).unwrap(), original);
        assert!(!job.destination.join("wait.txt").try_exists().unwrap());
    }
    let c = Control::default();
    reviewed_action(&jobs, id, revision, RecoveryAction::Resume, &c).unwrap();
    assert_eq!(fs::read(job.destination.join("wait.txt")).unwrap(), b"hold");
    let closed = fs::read(&record).unwrap();
    let check = Control::default();
    assert!(reviewed_action(&jobs, id, revision, RecoveryAction::Recheck, &check).is_err());
    assert_eq!(check.bytes.load(Relaxed), 0);
    let rows = history_page(&jobs, None).unwrap();
    let Pending::Ready {
        revision: latest,
        recheck: true,
        ..
    } = &rows.jobs[0]
    else {
        panic!("missing completion")
    };
    reviewed_action(&jobs, id, latest, RecoveryAction::Recheck, &check).unwrap();
    assert_eq!(check.complete.load(Relaxed), 2);
    assert_eq!(fs::read(record).unwrap(), closed);
}
