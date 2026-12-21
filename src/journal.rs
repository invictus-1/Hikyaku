//! Local append-only job records. A completed job is closed by a final record.
//! Event lines are independently checksummed. Nothing here runs on startup.
use super::*;
use std::{
    collections::HashMap,
    io::{BufRead, BufReader},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Serialize, Deserialize)]
pub(super) struct Snapshot {
    pub job: Job,
    pub items: Vec<Item>,
    pub root: PathBuf,
}
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub(super) struct Proof {
    pub hash: String,
    pub streams: Vec<(String, String)>,
}
#[derive(Serialize, Deserialize, Debug, Clone)]
pub(super) enum Event {
    Partial(usize, PathBuf, u64, u32),
    Swap(usize, PathBuf),
    Backup(usize, PathBuf, u64, Proof),
    // Legacy publications have no digest until a separate Checked record.
    Published(usize, PathBuf, Option<PathBuf>),
    MoveReady(usize, PathBuf, PathBuf, Proof),
    CopyChecked(usize, PathBuf, Proof),
    Finished(usize),
    Checked(usize, Proof),
    Closed,
}
#[derive(Default)]
pub(super) struct State {
    pub partial: Option<(PathBuf, u64, u32)>,
    pub previous: Option<PathBuf>,
    pub previous_proof: Option<(u64, Proof)>,
    pub published: Option<(PathBuf, Option<PathBuf>)>,
    pub done: bool,
    pub proof: Option<Proof>,
}
pub(super) struct Journal {
    pub writer: Mutex<File>,
    loaded_revision: Option<blake3::Hash>,
    pub states: HashMap<usize, State>,
}
fn encode<T: Serialize>(obj: &T) -> io::Result<Vec<u8>> {
    let mut b = serde_json::to_vec(obj)?;
    let checksum = blake3::hash(&b);
    b.push(b'\t');
    b.extend(checksum.to_hex().as_bytes());
    b.push(b'\n');
    Ok(b)
}
fn decode<T: serde::de::DeserializeOwned>(line: &[u8]) -> io::Result<T> {
    let Some(split) = line.iter().rposition(|&b| b == b'\t') else {
        return Err(issue("Incomplete recovery record"));
    };
    let (body, tail) = line.split_at(split);
    if blake3::hash(body).to_hex().as_bytes() != &tail[1..] {
        return Err(issue("Recovery record checksum failed"));
    }
    Ok(serde_json::from_slice(body)?)
}
impl Journal {
    pub fn start(dir: &Path, job: &Job, items: &[Item], root: &Path) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = dir.join(format!("{stamp}-{}.job", std::process::id()));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(FILE_SHARE_READ)
            .open(path)?;
        file.write_all(&encode(&Snapshot {
            job: job.clone(),
            items: items.to_vec(),
            root: root.into(),
        })?)?;
        file.sync_all()?;
        Ok(Self {
            writer: Mutex::new(file),
            states: HashMap::new(),
            loaded_revision: None,
        })
    }
    pub fn record(&self, event: Event, durable: bool) -> io::Result<()> {
        let bytes = encode(&event)?;
        let mut file = self.writer.lock().unwrap();
        file.write_all(&bytes)?;
        if durable {
            file.sync_all()?;
        }
        Ok(())
    }
    fn check_revision(&self, expected: Option<&str>) -> io::Result<()> {
        if let Some(revision) = expected
            && !self
                .loaded_revision
                .is_some_and(|hash| hash.to_hex().as_str() == revision)
        {
            return Err(issue(
                "Transfer record changed. Reopen Recovery and review it again.",
            ));
        }
        Ok(())
    }
    pub fn open(path: &Path) -> io::Result<(Self, Snapshot)> {
        Self::load(path, true, false)
    }
    fn load(path: &Path, writable: bool, completed: bool) -> io::Result<(Self, Snapshot)> {
        let file = OpenOptions::new()
            .read(true)
            .append(writable)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        plain(&file.metadata()?)?;
        Self::read_file(file, completed)
    }
    fn read_file(file: File, completed: bool) -> io::Result<(Self, Snapshot)> {
        let mut reader = BufReader::new(&file);
        let mut line = Vec::new();
        reader.read_until(b'\n', &mut line)?;
        // Bind desktop approval to the exact bytes that produced the row.
        // This includes the events, even when the transfer plan is unchanged.
        let mut digest = blake3::Hasher::new();
        digest.update(&line);
        let snapshot: Snapshot = decode(
            line.strip_suffix(b"\n")
                .ok_or_else(|| issue("Missing transfer plan"))?,
        )?;
        let mut states = HashMap::<usize, State>::new();
        let mut closed = false;
        loop {
            line.clear();
            if reader.read_until(b'\n', &mut line)? == 0 {
                break;
            }
            digest.update(&line);
            let record = decode::<Event>(line.strip_suffix(b"\n").ok_or_else(|| {
                issue("Interrupted journal write. Inspect files before retrying.")
            })?)?;
            if closed {
                return Err(issue("Unexpected records after job completion"));
            }
            match record {
                Event::Partial(i, p, id, volume) => {
                    states.entry(i).or_default().partial = Some((p, id, volume))
                }
                Event::Swap(i, p) => {
                    let state = states.entry(i).or_default();
                    state.previous = Some(p);
                    state.previous_proof = None;
                }
                Event::Backup(i, p, len, proof) => {
                    let state = states.entry(i).or_default();
                    state.previous = Some(p);
                    state.previous_proof = Some((len, proof));
                }
                Event::Published(i, dst, old) => {
                    states.entry(i).or_default().published = Some((dst, old))
                }
                Event::MoveReady(i, dst, retained, proof) => {
                    let state = states.entry(i).or_default();
                    state.published = Some((dst, Some(retained)));
                    state.proof = Some(proof);
                }
                Event::CopyChecked(i, dst, proof) => {
                    let state = states.entry(i).or_default();
                    state.published = Some((dst, None));
                    state.proof = Some(proof);
                    state.done = true;
                }
                Event::Finished(i) => states.entry(i).or_default().done = true,
                Event::Checked(i, proof) => {
                    let state = states.entry(i).or_default();
                    state.done = true;
                    state.proof = Some(proof);
                }
                Event::Closed => closed = true,
            }
        }
        if completed != closed {
            return Err(issue(if closed {
                "Job already completed"
            } else {
                "Job is incomplete"
            }));
        }
        if states.keys().any(|i| *i >= snapshot.items.len())
            || (closed
                && (states.len() != snapshot.items.len() || states.values().any(|s| !s.done)))
        {
            return Err(issue("Incomplete or invalid file records"));
        }
        // Older Swap events save a path but no proof of the bytes at that path.
        // Refuse the entire unfinished batch during both listing and replay,
        // before any unrelated worker or journal finalization can run.
        if !closed {
            for (i, item) in snapshot.items.iter().enumerate() {
                let state = states.get(&i);
                if state.is_some_and(|s| s.done) {
                    continue;
                }
                if let Some(s) = state
                    && let Some(path) = &s.previous
                    && s.previous_proof.is_none()
                {
                    return Err(issue(format!(
                        "No saved checksum for the previous version. Keep all files and inspect {} before starting a new transfer.",
                        path.display()
                    )));
                }
                // Completed publications are rechecked from their proofs. A
                // verified backup can still be restored without copying a source.
                if state.is_some_and(|s| s.published.is_some() || s.previous_proof.is_some()) {
                    continue;
                }
                if item.source_version.is_none()
                    && (matches!(snapshot.job.mode, Mode::Move) || item.approved.is_some())
                {
                    return Err(issue(format!(
                        "No saved source identity. Review {} and start a new transfer to an empty folder.",
                        item.src.display()
                    )));
                }
            }
        }
        drop(reader);
        Ok((
            Self {
                writer: Mutex::new(file),
                states,
                loaded_revision: Some(digest.finalize()),
            },
            snapshot,
        ))
    }
}
#[derive(Serialize)]
#[serde(untagged)]
pub enum Pending {
    Ready {
        id: String,
        revision: String,
        job: Job,
        files: usize,
        completed: usize,
        recheck: bool,
        inspectable: bool,
    },
    Unavailable {
        id: String,
        problem: String,
    },
}
impl Pending {
    pub fn id(&self) -> &str {
        match self {
            Self::Ready { id, .. } | Self::Unavailable { id, .. } => id,
        }
    }
}
pub struct HistoryPage {
    pub jobs: Vec<Pending>,
    pub older: Option<String>,
}
pub fn pending(dir: &Path) -> io::Result<Vec<Pending>> {
    Ok(list(dir, 0, None)?.jobs)
}
pub fn history(dir: &Path) -> io::Result<Vec<Pending>> {
    Ok(history_page(dir, None)?.jobs)
}
/// The first page includes all unfinished records. Later requests add
/// completed jobs strictly older than the last displayed journal name.
pub fn history_page(dir: &Path, before: Option<&str>) -> io::Result<HistoryPage> {
    if let Some(id) = before {
        validate_id(id)?;
    }
    list(dir, 5, before)
}
fn is_closed(file: &mut File, end: &[u8]) -> io::Result<bool> {
    if file.metadata()?.len() < end.len() as u64 {
        return Ok(false);
    }
    let mut tail = vec![0; end.len()];
    file.seek(io::SeekFrom::End(-(tail.len() as i64)))?;
    file.read_exact(&mut tail)?;
    file.rewind()?;
    Ok(tail == end)
}
fn list(dir: &Path, recent: usize, before: Option<&str>) -> io::Result<HistoryPage> {
    let mut page = HistoryPage {
        jobs: vec![],
        older: None,
    };
    if !dir.try_exists()? {
        return Ok(page);
    }
    let mut entries = fs::read_dir(dir)?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(|e| std::cmp::Reverse(e.file_name()));
    let mut shown = 0;
    let mut last = None;
    let end = encode(&Event::Closed)?;
    for de in entries {
        let path = de.path();
        if path.extension().is_none_or(|s| s != "job") {
            continue;
        }
        let id = de.file_name().to_string_lossy().to_string();
        if before.is_some_and(|limit| id.as_str() >= limit) {
            continue;
        }
        let unavailable = |err: io::Error| Pending::Unavailable {
            id: id.clone(),
            problem: err.to_string(),
        };
        // Never let one locked, invalid or unreadable journal hide the others.
        // Use one handle for both the tail check and the validated record.
        let probe = (|| -> io::Result<_> {
            validate_id(&id)?;
            let mut file = open(&path, false)?;
            let closed = is_closed(&mut file, &end)?;
            Ok((file, closed))
        })();
        let (file, closed) = match probe {
            Ok(result) => result,
            Err(err) => {
                if before.is_none() {
                    page.jobs.push(unavailable(err));
                }
                continue;
            }
        };
        if closed && shown >= recent {
            if page.older.is_none() {
                page.older = last.take();
            }
            if before.is_some() {
                break;
            }
            continue;
        }
        if !closed && before.is_some() {
            continue;
        }
        let (journal, snapshot) = match Journal::read_file(file, closed) {
            Ok(data) => data,
            Err(err) => {
                page.jobs.push(unavailable(err));
                continue;
            }
        };
        let count = journal
            .states
            .values()
            .filter(|s| s.proof.is_some())
            .count();
        if closed {
            if count == 0 {
                continue;
            }
            shown += 1;
            last = Some(id.clone());
        }
        page.jobs.push(Pending::Ready {
            recheck: closed,
            inspectable: !closed
                && (count > 0 || journal.states.values().any(|s| s.previous_proof.is_some())),
            id,
            revision: journal
                .loaded_revision
                .expect("parsed journal")
                .to_hex()
                .to_string(),
            job: snapshot.job,
            files: if closed { count } else { snapshot.items.len() },
            completed: journal.states.values().filter(|x| x.done).count(),
        });
    }
    Ok(page)
}
#[path = "audit.rs"]
mod audit;
pub use audit::{inspect_interrupted, recheck};
fn validate_id(id: &str) -> io::Result<()> {
    if !id
        .strip_suffix(".job")
        .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit() || b == b'-'))
    {
        return Err(issue("Invalid recovery ID"));
    }
    Ok(())
}
pub enum RecoveryAction {
    Resume,
    Inspect,
    Recheck,
}
pub fn reviewed_action(
    dir: &Path,
    id: &str,
    revision: &str,
    action: RecoveryAction,
    c: &Control,
) -> io::Result<Duration> {
    match action {
        RecoveryAction::Resume => resume_record(dir, id, c, Some(revision)),
        RecoveryAction::Inspect => audit::read_saved(dir, id, c, false, Some(revision)),
        RecoveryAction::Recheck => audit::read_saved(dir, id, c, true, Some(revision)),
    }
}
pub fn resume(dir: &Path, id: &str, c: &Control) -> io::Result<Duration> {
    resume_record(dir, id, c, None)
}
fn resume_record(
    dir: &Path,
    id: &str,
    c: &Control,
    revision: Option<&str>,
) -> io::Result<Duration> {
    let start = Instant::now();
    validate_id(id)?;
    let (
        journal,
        Snapshot {
            mut job,
            items,
            root,
        },
    ) = Journal::open(&dir.join(id))?;
    journal.check_revision(revision)?;
    if !root.is_absolute()
        || resolve_existing(&root)? != root
        || resolve_existing(&job.destination)? != root
    {
        return Err(issue("The destination folder has changed"));
    }
    if job.algorithm == "Off" {
        job.algorithm = "BLAKE3".into();
    }
    if !NAMES.contains(&job.algorithm.as_str()) || matches!(job.mode, Mode::Test) {
        return Err(issue("Unsupported recovery settings"));
    }
    let mut dirs = HashSet::new();
    let mut locks = vec![guard_dir(&root)?];
    // A completed record is evidence about the past. Check the actual files
    // before any worker can extend a partial or rename a replacement.
    audit::check_completed(&journal, &job, &items, &root, c)?;
    let mut remaining = vec![];
    for (i, item) in items.into_iter().enumerate() {
        c.checkpoint()?;
        if journal.states.get(&i).is_some_and(|s| s.done) {
            continue;
        }
        if !item.dst.starts_with(&root)
            || item.dst == root
            || !item.src.is_absolute()
            || item.dst == item.src
        {
            return Err(issue("Unsafe recovery path"));
        }
        // check_completed already verified both files and any previous
        // version. Only the journal needs finishing after this interruption.
        if let Some(state) = journal.states.get(&i)
            && let Some((dst, Some(retained))) = &state.published
            && let Some(proof) = &state.proof
        {
            journal.record(Event::Finished(i), false)?;
            c.count.fetch_add(1, Relaxed);
            c.record(Entry {
                source: item.src,
                target: dst.clone(),
                size: item.len,
                status: "Recovered".into(),
                hash: proof.hash.clone(),
                detail: format!(
                    "Move rechecked. Original retained at {}",
                    retained.display()
                ),
            });
            continue;
        }
        for p in [&item.src, &item.dst] {
            let parent = p.parent().ok_or_else(|| issue("Invalid folder"))?;
            if dirs.insert(parent.to_owned()) {
                locks.push(guard_dir(parent)?);
                if resolve_existing(parent)? != parent {
                    return Err(issue("Folder redirected since the interruption"));
                }
            }
        }
        c.total.fetch_add(item.len, Relaxed);
        c.count.fetch_add(1, Relaxed);
        remaining.push((i, item))
    }
    dispatch(&job, c, &remaining, Some(&journal), None)?;
    Ok(start.elapsed())
}

#[cfg(test)]
mod published_tests {
    use super::*;

    // Construct the filesystem and journal as they might look immediately after
    // a crash. No actual source needs to be moved, replaced or removed.
    struct Interrupted {
        jobs: PathBuf,
        id: String,
        src: PathBuf,
        dst: PathBuf,
        retained: PathBuf,
    }

    fn fixture(legacy: bool, destination: &[u8], saved: Option<&[u8]>) -> Interrupted {
        let root = PathBuf::from("local").join(format!(
            "published-{}-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            ID.fetch_add(1, Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let jobs = root.join("jobs");
        let dest = root.join("out");
        fs::create_dir(&dest).unwrap();
        let src = root.join("sample.bin");
        let dst = dest.join("sample.bin");
        let retained = unique(&src, "moved");
        File::create_new(&dst)
            .unwrap()
            .write_all(destination)
            .unwrap();
        if let Some(bytes) = saved {
            File::create_new(&retained)
                .unwrap()
                .write_all(bytes)
                .unwrap();
        }
        let job = Job {
            sources: vec![src.clone()],
            destination: dest.clone(),
            mode: Mode::Move,
            conflict: Conflict::Skip,
            algorithm: "BLAKE3".into(),
            workers: 1,
            expected: String::new(),
        };
        let items = [Item {
            src: src.clone(),
            dst: dst.clone(),
            len: 4,
            modified: 0,
            approved: None,
            approved_id: None,
            source_version: None,
        }];
        let journal = Journal::start(&jobs, &job, &items, &dest).unwrap();
        let record = if legacy {
            Event::Published(0, dst.clone(), Some(retained.clone()))
        } else {
            Event::MoveReady(
                0,
                dst.clone(),
                retained.clone(),
                Proof {
                    hash: blake3::hash(b"good").to_hex().to_string(),
                    streams: vec![],
                },
            )
        };
        journal.record(record, true).unwrap();
        drop(journal);
        let id = pending(&jobs).unwrap()[0].id().to_owned();
        Interrupted {
            jobs,
            id,
            src,
            dst,
            retained,
        }
    }

    impl Interrupted {
        fn blocked(&self, reason: &str) {
            let path = self.jobs.join(&self.id);
            let before = fs::read(&path).unwrap();
            let c = Control::default();
            let error = resume(&self.jobs, &self.id, &c).unwrap_err().to_string();
            assert!(error.contains(reason), "{error}");
            assert_eq!(c.complete.load(Relaxed), 0);
            assert_eq!(c.bytes.load(Relaxed), 0);
            assert_eq!(fs::read(path).unwrap(), before);
            assert_eq!(pending(&self.jobs).unwrap().len(), 1);
        }
    }
    #[test]
    fn inspection_reports_both_paths_without_resuming_an_ambiguous_move() {
        let f = fixture(false, b"good", None);
        File::create_new(&f.src)
            .unwrap()
            .write_all(b"good")
            .unwrap();
        let path = f.jobs.join(&f.id);
        let before = fs::read(&path).unwrap();
        assert!(matches!(
            &history(&f.jobs).unwrap()[..],
            [Pending::Ready {
                inspectable: true,
                recheck: false,
                ..
            }]
        ));
        let c = Control::default();
        inspect_interrupted(&f.jobs, &f.id, &c).unwrap();
        assert_eq!(c.complete.load(Relaxed), 1);
        assert_eq!(c.failed.load(Relaxed), 1);
        assert_eq!(c.log.lock().unwrap()[1].source, f.retained);
        assert_eq!(fs::read(path).unwrap(), before);
        assert_eq!(fs::read(&f.src).unwrap(), b"good");
        assert_eq!(fs::read(&f.dst).unwrap(), b"good");
        assert!(!f.retained.exists());
        f.blocked("original path");
    }

    #[test]
    fn interrupted_move_verifies_both_paths_before_closing() {
        let f = fixture(false, b"good", Some(b"good"));
        let c = Control::default();
        resume(&f.jobs, &f.id, &c).unwrap();
        assert_eq!(c.log.lock().unwrap()[0].status, "Recovered");
        assert_eq!(c.bytes.load(Relaxed), 0);
        assert_eq!(c.complete.load(Relaxed), 1);
        assert_eq!(c.skipped.load(Relaxed), 0);
        assert!(pending(&f.jobs).unwrap().is_empty());
        let audit = Control::default();
        recheck(&f.jobs, &f.id, &audit).unwrap();
        assert_eq!(audit.complete.load(Relaxed), 2);
        assert_eq!(fs::read(f.dst).unwrap(), b"good");
        assert_eq!(fs::read(f.retained).unwrap(), b"good");
        assert!(!f.src.exists());
    }
    #[test]
    fn interrupted_move_rejects_equal_size_damage_and_missing_files() {
        fixture(false, b"oops", Some(b"good")).blocked("Destination failed recheck");
        fixture(false, b"good", Some(b"oops")).blocked("Retained original failed recheck");
        fixture(false, b"good", None).blocked("Retained original failed recheck");
    }
    #[test]
    fn interrupted_move_preserves_ambiguous_or_legacy_states() {
        let f = fixture(false, b"good", None);
        File::create_new(&f.src)
            .unwrap()
            .write_all(b"good")
            .unwrap();
        f.blocked("original path");
        assert_eq!(fs::read(f.src).unwrap(), b"good");
        assert!(!f.retained.exists());
        fixture(true, b"good", Some(b"good")).blocked("no completed verification record");
    }
    #[test]
    fn interrupted_move_checks_streams_and_previous_version() {
        let f = fixture(false, b"good", Some(b"good"));
        File::create_new(stream_path(&f.dst, ":note"))
            .unwrap()
            .write_all(b"extra")
            .unwrap();
        f.blocked("Named streams changed");
        let f = fixture(false, b"good", Some(b"good"));
        let (journal, _) = Journal::open(&f.jobs.join(&f.id)).unwrap();
        let previous = unique(&f.dst, "previous");
        journal
            .record(
                Event::Backup(
                    0,
                    previous.clone(),
                    3,
                    Proof {
                        hash: blake3::hash(b"old").to_hex().to_string(),
                        streams: vec![],
                    },
                ),
                true,
            )
            .unwrap();
        drop(journal);
        File::create_new(previous)
            .unwrap()
            .write_all(b"bad")
            .unwrap();
        f.blocked("Previous version failed recheck");
    }
}

#[test]
fn recover_between_replacement_renames() {
    let root = PathBuf::from("local").join(format!(
        "swap-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let jobs = root.join("jobs");
    let dest = root.join("out");
    fs::create_dir_all(&dest).unwrap();
    let src = root.join("file");
    fs::write(&src, b"new content").unwrap();
    fs::write(dest.join("file"), b"original").unwrap();
    let src = src.canonicalize().unwrap();
    let dest = dest.canonicalize().unwrap();
    let target = dest.join("file");
    let job = Job {
        sources: vec![src.clone()],
        destination: dest.clone(),
        mode: Mode::Copy,
        conflict: Conflict::Newer,
        algorithm: "BLAKE3".into(),
        workers: 1,
        expected: String::new(),
    };
    let items = [Item {
        approved: None,
        approved_id: None,
        source_version: None,
        src: src.clone(),
        dst: target.clone(),
        len: 11,
        modified: src.metadata().unwrap().last_write_time(),
    }];
    let journal = Journal::start(&jobs, &job, &items, &dest).unwrap();
    let backup = unique(&target, "previous");
    journal
        .record(
            Event::Backup(
                0,
                backup.clone(),
                8,
                Proof {
                    hash: blake3::hash(b"original").to_hex().to_string(),
                    streams: vec![],
                },
            ),
            true,
        )
        .unwrap();
    rename(&open(&target, true).unwrap(), &backup).unwrap();
    drop(journal);
    // A later change to the source must not prevent restoration of the old file.
    File::options()
        .append(true)
        .open(src)
        .unwrap()
        .write_all(b"!")
        .unwrap();
    let c = Control::default();
    resume(&jobs, pending(&jobs).unwrap()[0].id(), &c).unwrap();
    assert_eq!(c.failed.load(Relaxed), 1);
    assert_eq!(fs::read(target).unwrap(), b"original");
}
