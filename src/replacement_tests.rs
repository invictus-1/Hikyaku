//! Isolated copy-only fixtures. Never address an existing user destination.
use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy)]
pub(super) enum Fault {
    DiskFull,
    Disconnected,
    Offline,
    Interrupted,
}

struct Fixture {
    job: Job,
    jobs: PathBuf,
    target: PathBuf,
}

fn write(path: &Path, data: &[u8]) {
    File::create_new(path).unwrap().write_all(data).unwrap();
}

impl Fixture {
    fn new() -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        fs::create_dir_all("local").unwrap();
        let root =
            PathBuf::from("local").join(format!("replace-{stamp}-{}", ID.fetch_add(1, Relaxed)));
        fs::create_dir(&root).unwrap();
        let destination = root.join("out");
        fs::create_dir(&destination).unwrap();
        let src = root.join("sample.bin");
        let target = destination.join("sample.bin");
        write(&src, b"incoming");
        write(&target, b"previous");
        let job = Job {
            sources: vec![src],
            destination,
            mode: Mode::Copy,
            algorithm: "BLAKE3".into(),
            workers: 1,
            conflict: Conflict::Ask,
            expected: String::new(),
        };
        Self {
            job,
            jobs: root.join("jobs"),
            target,
        }
    }
    fn attempt(&self, fault: Option<Fault>) -> Control {
        let c = Control {
            fault,
            ..Default::default()
        };
        run_interactive(&self.job, &c, &self.jobs, &|rows| {
            assert_eq!(rows.len(), 1);
            Ok(Conflict::Replace)
        })
        .unwrap();
        assert_eq!(fs::read(&self.job.sources[0]).unwrap(), b"incoming");
        c
    }
    fn id(&self) -> String {
        fs::read_dir(&self.jobs)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .file_name()
            .into_string()
            .unwrap()
    }
    fn backup(&self) -> PathBuf {
        fs::read_dir(&self.job.destination)
            .unwrap()
            .flatten()
            .find(|e| e.file_name().to_string_lossy().ends_with("-previous"))
            .unwrap()
            .path()
    }
    fn verify(&self) {
        assert_eq!(fs::read(&self.job.sources[0]).unwrap(), b"incoming");
        assert_eq!(fs::read(&self.target).unwrap(), b"incoming");
        assert_eq!(fs::read(self.backup()).unwrap(), b"previous");
        let audit = Control::default();
        recheck(&self.jobs, &self.id(), &audit).unwrap();
        assert_eq!(audit.complete.load(Relaxed), 2);
        assert_eq!(audit.failed.load(Relaxed), 0);
    }
}

#[test]
fn name_confirmation_stops_on_an_unrelated_same_length_file() {
    let f = Fixture::new();
    let c = Control::default();
    let incoming = open(&f.job.sources[0], false).unwrap();
    let error = confirm_name(&c, "replacement", &f.target, &incoming, 8).unwrap_err();
    assert!(error.to_string().contains("Cannot confirm replacement"));
    assert!(c.is_stopped());
    assert!(c.safety_error.get().unwrap().contains("sample.bin"));
    assert_eq!(fs::read(&f.target).unwrap(), b"previous");
    assert_eq!(fs::read(&f.job.sources[0]).unwrap(), b"incoming");
}

#[test]
fn verified_copy_retains_previous_version() {
    let f = Fixture::new();
    let c = f.attempt(None);
    assert_eq!(c.complete.load(Relaxed), 1, "{:?}", c.log.lock().unwrap());
    f.verify();
}

#[test]
fn interrupted_publication_rechecks_then_recovers() {
    let f = Fixture::new();
    let c = f.attempt(Some(Fault::Interrupted));
    assert_eq!(c.failed.load(Relaxed), 1);
    assert!(!f.target.try_exists().unwrap());
    assert_eq!(fs::read(f.backup()).unwrap(), b"previous");
    let path = f.jobs.join(f.id());
    let before = fs::read(&path).unwrap();
    let inspection = Control::default();
    inspect_interrupted(&f.jobs, &f.id(), &inspection).unwrap();
    assert_eq!(inspection.complete.load(Relaxed), 1);
    assert_eq!(inspection.failed.load(Relaxed), 0);
    assert_eq!(
        inspection.log.lock().unwrap()[0].source.file_name(),
        f.backup().file_name()
    );
    assert_eq!(fs::read(path).unwrap(), before);
    assert!(!f.target.try_exists().unwrap());
    assert_eq!(fs::read(f.backup()).unwrap(), b"previous");
    let retry = Control::default();
    resume(&f.jobs, &f.id(), &retry).unwrap();
    assert_eq!(
        retry.complete.load(Relaxed),
        1,
        "{:?}",
        retry.log.lock().unwrap()
    );
    f.verify();
}

#[test]
fn space_and_device_errors_leave_both_versions_available() {
    for fault in [Fault::DiskFull, Fault::Disconnected] {
        let f = Fixture::new();
        let c = f.attempt(Some(fault));
        assert_eq!(c.failed.load(Relaxed), 1);
        assert_eq!(fs::read(&f.target).unwrap(), b"previous");
        assert_eq!(pending(&f.jobs).unwrap().len(), 1);
        let retry = Control::default();
        resume(&f.jobs, &f.id(), &retry).unwrap();
        assert_eq!(
            retry.complete.load(Relaxed),
            1,
            "{:?}",
            retry.log.lock().unwrap()
        );
        f.verify();
    }
}

#[test]
fn active_writer_cannot_be_replaced() {
    let f = Fixture::new();
    let c = Control::default();
    let writer = Mutex::new(None);
    run_interactive(&f.job, &c, &f.jobs, &|_| {
        *writer.lock().unwrap() = Some(OpenOptions::new().append(true).open(&f.target)?);
        Ok(Conflict::Replace)
    })
    .unwrap();
    assert_eq!(c.failed.load(Relaxed), 1);
    drop(writer);
    assert_eq!(fs::read(f.target).unwrap(), b"previous");
    assert_eq!(fs::read(&f.job.sources[0]).unwrap(), b"incoming");
}

#[test]
fn swapped_same_size_and_timestamp_is_refused() {
    let f = Fixture::new();
    let c = Control::default();
    let reviewed = f.target.with_file_name("reviewed.bin");
    run_interactive(&f.job, &c, &f.jobs, &|_| {
        let stamp = f.target.metadata()?.modified()?;
        rename(&open(&f.target, true)?, &reviewed)?;
        let mut other = File::create_new(&f.target)?;
        other.write_all(b"switched")?;
        other.set_modified(stamp)?;
        Ok(Conflict::Replace)
    })
    .unwrap();
    assert_eq!(c.failed.load(Relaxed), 1);
    assert!(
        c.log.lock().unwrap()[0]
            .detail
            .contains("changed after review")
    );
    assert_eq!(fs::read(reviewed).unwrap(), b"previous");
    assert_eq!(fs::read(f.target).unwrap(), b"switched");
}

#[test]
fn source_swap_during_review_preserves_both_inputs_and_destination_on_resume() {
    for choice in [Conflict::Replace, Conflict::Both] {
        let f = Fixture::new();
        let src = &f.job.sources[0];
        let reviewed = src.with_file_name("reviewed-source.bin");
        let c = Control::default();
        run_interactive(&f.job, &c, &f.jobs, &|_| {
            let time = src.metadata()?.modified()?;
            rename(&open(src, true)?, &reviewed)?;
            let mut other = File::create_new(src)?;
            other.write_all(b"switched")?;
            other.set_modified(time)?;
            Ok(choice.clone())
        })
        .unwrap();
        let retry = Control::default();
        resume(&f.jobs, &f.id(), &retry).unwrap();
        for attempt in [&c, &retry] {
            assert_eq!(attempt.failed.load(Relaxed), 1);
            assert!(
                attempt.log.lock().unwrap()[0]
                    .detail
                    .contains("Source changed since scan")
            );
            assert_eq!(attempt.bytes.load(Relaxed), 0);
        }
        assert_eq!(fs::read(&reviewed).unwrap(), b"incoming");
        assert_eq!(fs::read(src).unwrap(), b"switched");
        assert_eq!(fs::read(&f.target).unwrap(), b"previous");
        assert_eq!(fs::read_dir(&f.job.destination).unwrap().count(), 1);
    }
}

#[test]
fn cut_plan_records_identity_even_without_a_collision() {
    let mut f = Fixture::new();
    f.job.mode = Mode::Move;
    let ctrl = Control::default();
    let mut plan = Plan {
        job: &f.job,
        ctrl: &ctrl,
        items: Vec::new(),
        locks: Vec::new(),
        reserved: HashSet::new(),
    };
    let src = &f.job.sources[0];
    let fresh = f.job.destination.join("fresh.bin");
    plan.walk(src.clone(), fresh.clone()).unwrap();
    let saved = serde_json::to_vec(&plan.items[0]).unwrap();
    let restored: Item = serde_json::from_slice(&saved).unwrap();
    let current = SourceVersion::read(&open(src, false).unwrap()).unwrap();
    assert!(restored.source_version == Some(current));
    assert!(!fresh.try_exists().unwrap());
    assert_eq!(fs::read(src).unwrap(), b"incoming");
}

#[test]
fn replace_older_still_publishes_when_both_files_match_the_scan() {
    let mut f = Fixture::new();
    f.job.conflict = Conflict::Newer;
    File::options()
        .write(true)
        .open(&f.target)
        .unwrap()
        .set_modified(UNIX_EPOCH)
        .unwrap();
    let c = Control::default();
    run_saved(&f.job, &c, &f.jobs).unwrap();
    assert_eq!(c.complete.load(Relaxed), 1);
    f.verify();
}

#[test]
fn replace_older_refuses_a_different_older_destination() {
    let f = Fixture::new();
    let set_old = |p: &Path| {
        File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(UNIX_EPOCH)
            .unwrap()
    };
    set_old(&f.target);
    let original = f.target.with_file_name("original.bin");
    let c = Control::default();
    run_interactive(&f.job, &c, &f.jobs, &|_| {
        rename(&open(&f.target, true)?, &original)?;
        write(&f.target, b"switched");
        set_old(&f.target);
        Ok(Conflict::Newer)
    })
    .unwrap();
    assert_eq!(c.failed.load(Relaxed), 1);
    assert!(
        c.log.lock().unwrap()[0]
            .detail
            .contains("changed after review")
    );
    assert_eq!(fs::read(original).unwrap(), b"previous");
    assert_eq!(fs::read(&f.target).unwrap(), b"switched");
    assert_eq!(fs::read(&f.job.sources[0]).unwrap(), b"incoming");
}

#[test]
fn device_unavailable_through_rollback_reports_recovery_path() {
    let f = Fixture::new();
    let c = f.attempt(Some(Fault::Offline));
    assert_eq!(c.failed.load(Relaxed), 1);
    assert!(c.log.lock().unwrap()[0].detail.contains("-previous"));
    assert_eq!(fs::read(f.backup()).unwrap(), b"previous");
    assert!(!f.target.try_exists().unwrap());
    let retry = Control::default();
    resume(&f.jobs, &f.id(), &retry).unwrap();
    assert_eq!(retry.complete.load(Relaxed), 1);
    f.verify();
}

#[test]
fn unverified_replace_is_rejected_before_staging() {
    let mut f = Fixture::new();
    f.job.algorithm = "Off".into();
    let c = Control::default();
    let err = run_interactive(&f.job, &c, &f.jobs, &|_| Ok(Conflict::Replace)).unwrap_err();
    assert!(err.to_string().contains("verification"));
    assert!(!f.jobs.try_exists().unwrap());
    assert_eq!(fs::read(&f.target).unwrap(), b"previous");
    assert_eq!(fs::read_dir(&f.job.destination).unwrap().count(), 1);
}

#[test]
fn missing_backup_prevents_resume() {
    let f = Fixture::new();
    f.attempt(Some(Fault::Interrupted));
    let backup = f.backup();
    let retained = f.target.with_file_name("retained.bin");
    rename(&open(&backup, true).unwrap(), &retained).unwrap();
    let retry = Control::default();
    resume(&f.jobs, &f.id(), &retry).unwrap();
    assert_eq!(retry.failed.load(Relaxed), 1);
    assert!(!f.target.try_exists().unwrap());
    assert_eq!(fs::read(retained).unwrap(), b"previous");
    assert_eq!(fs::read(&f.job.sources[0]).unwrap(), b"incoming");
}
