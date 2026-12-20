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
    Published(usize, PathBuf, Option<PathBuf>),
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
        let mut reader = BufReader::new(&file);
        let mut line = Vec::new();
        reader.read_until(b'\n', &mut line)?;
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
        drop(reader);
        Ok((
            Self {
                writer: Mutex::new(file),
                states,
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
        job: Job,
        files: usize,
        completed: usize,
        recheck: bool,
    },
    Unavailable {
        id: String,
        problem: String,
    },
}
impl Pending {
    fn id(&self) -> &str {
        match self {
            Self::Ready { id, .. } | Self::Unavailable { id, .. } => id,
        }
    }
}
pub fn pending(dir: &Path) -> io::Result<Vec<Pending>> {
    list(dir, 0)
}
pub fn history(dir: &Path) -> io::Result<Vec<Pending>> {
    list(dir, 5)
}
fn list(dir: &Path, recent: usize) -> io::Result<Vec<Pending>> {
    if !dir.try_exists()? {
        return Ok(vec![]);
    }
    let mut rows = vec![];
    let mut entries = fs::read_dir(dir)?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(|e| std::cmp::Reverse(e.file_name()));
    let mut shown = 0;
    for de in entries {
        if !de.file_type()?.is_file() || de.path().extension().is_none_or(|s| s != "job") {
            continue;
        }
        let mut file = open(&de.path(), false)?;
        let mut closed = false;
        let end = encode(&Event::Closed)?;
        if file.metadata()?.len() >= end.len() as u64 {
            let mut tail = vec![0; end.len()];
            file.seek(io::SeekFrom::End(-(tail.len() as i64)))?;
            file.read_exact(&mut tail)?;
            closed = tail == end;
            if closed && shown >= recent {
                continue;
            }
        }
        drop(file);
        let id = de.file_name().to_string_lossy().to_string();
        let (journal, snapshot) = match Journal::load(&de.path(), false, closed) {
            Ok(data) => data,
            Err(err) => {
                rows.push(Pending::Unavailable {
                    id,
                    problem: err.to_string(),
                });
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
        }
        rows.push(Pending::Ready {
            recheck: closed,
            id,
            job: snapshot.job,
            files: if closed { count } else { snapshot.items.len() },
            completed: journal.states.values().filter(|x| x.done).count(),
        });
    }
    rows.sort_by(|a, b| b.id().cmp(a.id()));
    Ok(rows)
}
#[path = "audit.rs"]
mod audit;
pub use audit::recheck;
fn validate_id(id: &str) -> io::Result<()> {
    if !id
        .strip_suffix(".job")
        .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit() || b == b'-'))
    {
        return Err(issue("Invalid recovery ID"));
    }
    Ok(())
}
pub fn resume(dir: &Path, id: &str, c: &Control) -> io::Result<Duration> {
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
    if !root.is_absolute()
        || root.canonicalize()? != root
        || job.destination.canonicalize()? != root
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
        for p in [&item.src, &item.dst] {
            let parent = p.parent().ok_or_else(|| issue("Invalid folder"))?;
            if dirs.insert(parent.to_owned()) {
                locks.push(guard_dir(parent)?);
                if parent.canonicalize()? != parent {
                    return Err(issue("Folder redirected since the interruption"));
                }
            }
        }
        c.total.fetch_add(item.len, Relaxed);
        c.count.fetch_add(1, Relaxed);
        remaining.push((i, item))
    }
    dispatch(&job, c, &remaining, Some(&journal))?;
    Ok(start.elapsed())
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
        src: src.clone(),
        dst: target.clone(),
        len: 11,
        modified: src.metadata().unwrap().last_write_time(),
    }];
    let journal = Journal::start(&jobs, &job, &items, &dest).unwrap();
    let backup = unique(&target, "previous");
    journal
        .record(Event::Swap(0, backup.clone()), true)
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
