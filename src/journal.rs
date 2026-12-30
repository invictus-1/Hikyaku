//! The record of a transfer, for picking it up again and for checking it later.
//!
//! One line is added per step, each with its own checksum. After a power cut the
//! end of the record may be missing. That is allowed: what a lost line said is
//! found out again by looking at the files, so every readable part is useful.
use super::{disk::*, *};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Seek},
};

pub(super) const FORMAT: u32 = 3;

#[derive(Serialize, Deserialize, Clone)]
pub(super) struct Head {
    pub format: u32,
    pub job: Job,
    pub root: PathBuf,
    /// The destination drive's own number. Letters can change.
    pub volume: u64,
    /// The folder for replaced files.
    pub kept: String,
}
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub(super) struct Proof {
    pub hash: String,
    pub streams: Vec<(String, String)>,
}
#[derive(Serialize, Deserialize, Debug, Clone)]
pub(super) struct Done {
    pub status: String,
    /// Below the destination folder.
    pub target: PathBuf,
    pub size: u64,
    pub proof: Proof,
}
#[derive(Serialize, Deserialize)]
pub(super) enum Line {
    Head(Head),
    Items(Vec<Item>),
    Folders(Vec<Folder>),
    /// The plan is complete. Nothing is written to the destination before this.
    Planned(usize),
    Partial(usize, PathBuf, Identity),
    Done(usize, Done),
    Closed,
}
#[derive(Default)]
pub(super) struct State {
    pub partial: Option<(PathBuf, Identity)>,
    pub done: Option<Done>,
}
pub(super) struct Journal {
    writer: Mutex<Writer>,
    /// Ends the names of this transfer's unfinished copies.
    pub mark: String,
    pub states: HashMap<usize, State>,
}
struct Writer {
    file: File,
    /// How much of it is whole lines.
    good: u64,
}
pub(super) struct Saved {
    pub head: Head,
    pub items: Vec<Item>,
    pub folders: Vec<Folder>,
    pub states: HashMap<usize, State>,
    pub closed: bool,
    revision: blake3::Hash,
    good: u64,
}

fn encode(line: &Line) -> io::Result<Vec<u8>> {
    let mut b = serde_json::to_vec(line)?;
    let sum = blake3::hash(&b);
    b.push(b'\t');
    b.extend(sum.to_hex().as_bytes());
    b.push(b'\n');
    Ok(b)
}
fn decode(line: &[u8]) -> Option<Line> {
    let line = line.strip_suffix(b"\n")?;
    let split = line.iter().rposition(|&b| b == b'\t')?;
    let (body, sum) = line.split_at(split);
    if blake3::hash(body).to_hex().as_bytes() != &sum[1..] {
        return None;
    }
    serde_json::from_slice(body).ok()
}
impl Journal {
    pub fn start(dir: &Path, head: Head, items: &[Item], folders: &[Folder]) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let id = format!("{stamp}-{}.job", std::process::id());
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(FILE_SHARE_READ)
            .open(dir.join(&id))?;
        let journal = Self {
            mark: mark(&id),
            writer: Mutex::new(Writer { file, good: 0 }),
            states: HashMap::new(),
        };
        journal.record(&Line::Head(head), false)?;
        for part in items.chunks(1000) {
            journal.record(&Line::Items(part.to_vec()), false)?;
        }
        for part in folders.chunks(1000) {
            journal.record(&Line::Folders(part.to_vec()), false)?;
        }
        journal.record(&Line::Planned(items.len()), true)?;
        Ok(journal)
    }
    pub fn record(&self, line: &Line, durable: bool) -> io::Result<()> {
        let bytes = encode(line)?;
        let mut w = self.writer.lock().unwrap();
        if let Err(e) = w.file.write_all(&bytes) {
            // Half a line would hide everything after it.
            let good = w.good;
            let _ = w.file.set_len(good);
            let _ = w.file.seek(io::SeekFrom::Start(good));
            return Err(e);
        }
        w.good += bytes.len() as u64;
        if durable {
            w.file.sync_all()?;
        }
        Ok(())
    }
    pub fn sync(&self) -> io::Result<()> {
        self.writer.lock().unwrap().file.sync_all()
    }
    /// Opens a record to go on with it. A torn end is cut off first.
    fn reopen(path: &Path, revision: Option<&str>) -> io::Result<(Self, Saved)> {
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        plain(&file.metadata()?)?;
        let mut saved = read(&mut file)?;
        saved.check(revision)?;
        if saved.closed {
            return Err(issue("This transfer is already finished"));
        }
        file.set_len(saved.good)?;
        file.seek(io::SeekFrom::Start(saved.good))?;
        Ok((
            Self {
                writer: Mutex::new(Writer {
                    file,
                    good: saved.good,
                }),
                mark: mark(&path.file_name().unwrap_or_default().to_string_lossy()),
                states: std::mem::take(&mut saved.states),
            },
            saved,
        ))
    }
}
impl Saved {
    /// Ties what was confirmed in the window to exactly this record.
    fn check(&self, revision: Option<&str>) -> io::Result<()> {
        if revision.is_some_and(|r| self.revision.to_hex().as_str() != r) {
            return Err(issue(
                "The record changed in the meantime. Open Recovery again and look at it once more.",
            ));
        }
        Ok(())
    }
}
fn read(file: &mut File) -> io::Result<Saved> {
    file.rewind()?;
    let mut reader = BufReader::with_capacity(1 << 20, file);
    let mut line = vec![];
    let mut digest = blake3::Hasher::new();
    let mut good = 0;
    let mut head = None;
    let mut items: Vec<Item> = vec![];
    let mut folders = vec![];
    let mut planned = false;
    let mut closed = false;
    let mut states = HashMap::<usize, State>::new();
    loop {
        line.clear();
        if reader.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        let Some(record) = decode(&line) else {
            if head.is_none() && line.starts_with(b"{\"job\"") {
                return Err(issue("Written by an older preview of Hikyaku"));
            }
            break;
        };
        digest.update(&line);
        good += line.len() as u64;
        match record {
            Line::Head(h) if head.is_none() && h.format == FORMAT => head = Some(h),
            Line::Head(_) => return Err(issue("Written by another version of Hikyaku")),
            Line::Items(part) if !planned => items.extend(part),
            Line::Folders(part) if !planned => folders.extend(part),
            Line::Planned(n) => planned = n == items.len(),
            Line::Partial(i, path, id) if i < items.len() => {
                states.entry(i).or_default().partial = Some((path, id));
            }
            Line::Done(i, done) if i < items.len() => {
                states.entry(i).or_default().done = Some(done);
            }
            Line::Closed => {
                closed = true;
                break;
            }
            _ => return Err(issue("This record contradicts itself")),
        }
    }
    let head = head.ok_or_else(|| issue("This record can't be read"))?;
    if !planned {
        return Err(issue(
            "Interrupted before anything was copied. Start this transfer again",
        ));
    }
    let safe = |p: &Path| {
        p.components().next().is_some()
            && p.components()
                .all(|c| matches!(c, std::path::Component::Normal(_)))
    };
    let ways = std::path::Path::new(&head.kept);
    if !head.root.is_absolute()
        || !safe(ways)
        || ways.components().count() != 1
        || !NAMES.contains(&head.job.algorithm.as_str()) && head.job.algorithm != "Off"
        || matches!(head.job.mode, Mode::Test)
        || items.iter().any(|i| !i.src.is_absolute() || !safe(&i.rel))
        || folders
            .iter()
            .any(|f| !f.src.is_absolute() || !safe(&f.rel))
        || states
            .values()
            .any(|s| s.done.as_ref().is_some_and(|d| !safe(&d.target)))
    {
        return Err(issue("This record names places outside its folder"));
    }
    Ok(Saved {
        head,
        items,
        folders,
        states,
        closed,
        revision: digest.finalize(),
        good,
    })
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
        /// Finished. An unfinished one can be resumed.
        closed: bool,
        /// Files with a checksum to compare with.
        checkable: usize,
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
/// Unfinished transfers.
pub fn pending(dir: &Path) -> io::Result<Vec<Pending>> {
    let mut jobs = list(dir, 0, None)?.jobs;
    jobs.retain(|j| !matches!(j, Pending::Ready { closed: true, .. }));
    Ok(jobs)
}
pub fn history(dir: &Path) -> io::Result<Vec<Pending>> {
    Ok(history_page(dir, None)?.jobs)
}
/// The first page holds everything unfinished. Later ones add finished transfers
/// older than the last one shown.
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
    Ok(tail == end)
}
fn checkable(saved: &Saved) -> usize {
    saved
        .states
        .values()
        .filter(|s| s.done.as_ref().is_some_and(|d| !d.proof.hash.is_empty()))
        .count()
}
fn list(dir: &Path, recent: usize, before: Option<&str>) -> io::Result<HistoryPage> {
    let mut page = HistoryPage {
        jobs: vec![],
        older: None,
    };
    if !dir.try_exists()? {
        return Ok(page);
    }
    let mut names = vec![];
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|s| s == "job")
            && let Some(name) = path.file_name()
        {
            names.push((name.to_string_lossy().to_string(), path));
        }
    }
    names.sort_unstable();
    let end = encode(&Line::Closed)?;
    let mut shown = 0;
    let mut last = None;
    for (id, path) in names.into_iter().rev() {
        if before.is_some_and(|limit| id.as_str() >= limit) {
            continue;
        }
        // One unreadable record must not hide the others.
        let result = (|| {
            validate_id(&id)?;
            let mut file = open(&path, false)?;
            if is_closed(&mut file, &end)? {
                if shown >= recent {
                    return Ok(None);
                }
            } else if before.is_some() {
                return Ok(Some(None));
            }
            read(&mut file).map(|s| Some(Some(s)))
        })();
        match result {
            Err(e) => {
                if before.is_none() {
                    page.jobs.push(Pending::Unavailable {
                        id,
                        problem: e.to_string(),
                    });
                }
            }
            Ok(None) => {
                if page.older.is_none() {
                    page.older = last.take();
                }
                if before.is_some() {
                    break;
                }
            }
            Ok(Some(None)) => (),
            Ok(Some(Some(saved))) => {
                let checkable = checkable(&saved);
                if saved.closed {
                    if checkable == 0 {
                        continue;
                    }
                    shown += 1;
                    last = Some(id.clone());
                }
                page.jobs.push(Pending::Ready {
                    id,
                    revision: saved.revision.to_hex().to_string(),
                    files: saved.items.len(),
                    completed: saved.states.values().filter(|s| s.done.is_some()).count(),
                    closed: saved.closed,
                    checkable,
                    job: saved.head.job,
                });
            }
        }
    }
    Ok(page)
}
fn validate_id(id: &str) -> io::Result<()> {
    if !id
        .strip_suffix(".job")
        .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit() || b == b'-'))
    {
        return Err(issue("Invalid record"));
    }
    Ok(())
}

pub enum RecoveryAction {
    Resume,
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
        RecoveryAction::Recheck => recheck_record(dir, id, c, Some(revision)),
    }
}
/// Unfinished copies that couldn't be removed, or not even looked for.
#[derive(Debug, PartialEq)]
pub struct Left {
    /// The destination of their transfer.
    pub folder: PathBuf,
    /// It can't be reached.
    pub away: bool,
}
impl Left {
    pub fn why(&self) -> String {
        let folder = shown(&self.folder);
        let text = if self.away {
            key("{folder} can’t be reached. Its drive isn’t connected, or the folder has another place or name now. Unfinished copies of this transfer may still be in it.")
        } else {
            key("Some unfinished copies in {folder} couldn’t be removed. Another program may be using them.")
        };
        fill(text, &[("folder", &folder)])
    }
}
/// Takes a record out of the list, with the unfinished copies it left behind.
/// Finished copies and originals stay as they are. If some would stay behind, the
/// record is all that knows of them: then it stays, too, unless `anyway`.
pub fn forget(dir: &Path, id: &str, anyway: bool) -> io::Result<Option<Left>> {
    validate_id(id)?;
    let path = dir.join(id);
    let mut file = OpenOptions::new()
        .access_mode(0x8000_0000 | DELETE)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&path)?;
    plain(&file.metadata()?)?;
    let left = match read(&mut file) {
        Ok(saved) if !saved.closed => match locate(&saved.head) {
            Ok(root) => {
                let clean = sweep(&root, &mark(id), &saved.items, &saved.states, false);
                (!clean).then_some(Left {
                    folder: root,
                    away: false,
                })
            }
            Err(_) => Some(Left {
                folder: saved.head.root,
                away: true,
            }),
        },
        _ => None,
    };
    if left.is_none() || anyway {
        remove(&file)?;
    }
    Ok(left)
}
/// Every unfinished copy carries the mark of its transfer in its name.
fn mark(id: &str) -> String {
    format!("{}-partial", &blake3::hash(id.as_bytes()).to_hex()[..16])
}
/// Removes the unfinished copies of one transfer. `keep` can still be continued.
/// Says whether none was left behind.
fn sweep(
    root: &Path,
    mark: &str,
    items: &[Item],
    states: &HashMap<usize, State>,
    keep: bool,
) -> bool {
    let mut clean = true;
    let kept = states
        .values()
        .filter(|s| keep && s.done.is_none())
        .filter_map(|s| s.partial.as_ref()?.0.file_name())
        .collect::<HashSet<_>>();
    // Also where everything is done: it may have been copied a second time.
    let places = items
        .iter()
        .filter_map(|i| i.rel.parent())
        .collect::<HashSet<_>>();
    for place in places {
        let list = match fs::read_dir(root.join(place)) {
            Ok(list) => list,
            Err(e) => {
                // A folder that was never made has nothing in it.
                clean &= e.kind() == io::ErrorKind::NotFound;
                continue;
            }
        };
        for e in list {
            let Ok(e) = e else {
                clean = false;
                break;
            };
            let name = e.file_name();
            let text = name.to_string_lossy();
            let ours = text.contains(".hikyaku-") && text.ends_with(mark);
            if ours && !kept.contains(name.as_os_str()) {
                clean &= open(&e.path(), true).and_then(|f| remove(&f)).is_ok();
            }
        }
    }
    clean
}

/// Finds the destination again, also if its drive has another letter by now.
fn locate(head: &Head) -> io::Result<PathBuf> {
    let right = |root: &Path| {
        resolve_existing(root).is_ok_and(|r| r == root)
            && Volume::of(root).is_ok_and(|v| v.serial == head.volume)
    };
    if right(&head.root) {
        return Ok(head.root.clone());
    }
    if let Some(rest) = head
        .root
        .to_str()
        .and_then(|s| s.strip_prefix(r"\\?\"))
        .and_then(|s| s.get(1..))
        .filter(|s| s.starts_with(r":\"))
    {
        for letter in 'A'..='Z' {
            let root = PathBuf::from(format!(r"\\?\{letter}{rest}"));
            if right(&root) {
                return Ok(root);
            }
        }
    }
    Err(told(fill(
        "The folder {path} isn't there, or it is on another drive than before. Connect the drive this transfer was going to",
        &[("path", &shown(&head.root))],
    )))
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
    let _awake = Awake::new();
    validate_id(id)?;
    let (journal, saved) = Journal::reopen(&dir.join(id), revision)?;
    let mut job = saved.head.job.clone();
    if job.algorithm == "Off" {
        // What was written before the interruption has to be looked at.
        job.algorithm = "BLAKE3".into();
    }
    let root = locate(&saved.head)?;
    let _guard = guard_dir(&root)?;
    let mut ctx = Ctx::new(&job, c, Some(&journal), root, saved.head.kept.clone())?;
    ctx.resumed = true;
    make_folders(&ctx, &saved.folders);
    sweep(
        &ctx.root,
        &journal.mark,
        &saved.items,
        &journal.states,
        true,
    );
    let moving = matches!(job.mode, Mode::Move);
    let mut remaining = vec![];
    let mut again = vec![];
    c.phase(&ctx.root, tr("Looking at what is already there"));
    for (i, item) in saved.items.into_iter().enumerate() {
        c.checkpoint()?;
        c.count.fetch_add(1, Relaxed);
        c.total.fetch_add(item.len, Relaxed);
        let Some(done) = journal.states.get(&i).and_then(|s| s.done.as_ref()) else {
            remaining.push((i, item));
            continue;
        };
        let target = ctx.root.join(&done.target);
        let there = fs::symlink_metadata(&target).ok().filter(|m| m.is_file());
        let left_alone = done.status == "Skipped";
        if there.is_none() && !left_alone {
            // Gone. Copy it again if the original is there.
            remaining.push((i, item));
            continue;
        }
        let changed = !left_alone && there.is_some_and(|m| m.len() != done.size);
        if moving && !changed && done.status == "Verified" && fs::exists(&item.src)? {
            again.push((i, item, done.clone(), target));
            continue;
        }
        c.bytes.fetch_add(item.len, Relaxed);
        c.checked.fetch_add(item.len, Relaxed);
        c.reused.fetch_add(item.len, Relaxed);
        c.record(Entry {
            source: item.src,
            target,
            size: done.size,
            status: if changed { "Skipped" } else { &done.status }.into(),
            hash: if changed {
                String::new()
            } else {
                done.proof.hash.clone()
            },
            detail: if changed {
                tr("Copied before the interruption and changed since. It was left as it is")
            } else {
                tr("Finished before the interruption")
            }
            .into(),
        });
    }
    // Before an original goes, its copy is read once more: a while has passed.
    recheck_moves(&ctx, again)?;
    dispatch(&ctx, &remaining)?;
    finish(&ctx, &saved.folders)?;
    Ok(start.elapsed())
}

/// Compares finished copies with their recorded checksums. Only reads.
pub fn recheck(dir: &Path, id: &str, c: &Control) -> io::Result<Duration> {
    recheck_record(dir, id, c, None)
}
fn recheck_record(
    dir: &Path,
    id: &str,
    c: &Control,
    revision: Option<&str>,
) -> io::Result<Duration> {
    let start = Instant::now();
    let _awake = Awake::new();
    validate_id(id)?;
    let mut file = open(&dir.join(id), false)?;
    let saved = read(&mut file)?;
    saved.check(revision)?;
    let mut job = saved.head.job.clone();
    if job.algorithm == "Off" {
        job.algorithm = "BLAKE3".into();
    }
    job.mode = Mode::Test;
    job.expected = String::new();
    let root = locate(&saved.head)?;
    let mut states = saved.states.into_iter().collect::<Vec<_>>();
    states.sort_unstable_by_key(|(i, _)| *i);
    let items = states
        .into_iter()
        .filter_map(|(i, s)| s.done.map(|d| (i, d)))
        .filter(|(_, d)| !d.proof.hash.is_empty())
        .map(|(i, d)| {
            let item = Item {
                src: root.join(&d.target),
                rel: PathBuf::new(),
                len: d.size,
                modified: None,
                approved: None,
                proof: Some(d.proof),
            };
            (i, item)
        })
        .collect::<Vec<_>>();
    if items.is_empty() {
        return Err(issue("This transfer has no checksums to compare with"));
    }
    c.count.store(items.len(), Relaxed);
    c.total
        .store(items.iter().map(|(_, i)| i.len).sum(), Relaxed);
    let ctx = Ctx::new(&job, c, None, PathBuf::new(), String::new())?;
    dispatch(&ctx, &items)?;
    Ok(start.elapsed())
}
