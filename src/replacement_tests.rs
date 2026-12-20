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
