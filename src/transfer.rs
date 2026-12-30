//! Transfers: what is asked for, what it means for each file, and how it ends.
use crate::hash::{NAMES, hasher};
use crate::words::{also, count, fill, key, sentences, tenths, tr};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{
            AtomicU8, AtomicU64, AtomicUsize,
            Ordering::{Acquire, Relaxed, Release},
        },
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::Storage::FileSystem::*;
#[path = "disk.rs"]
mod disk;
#[path = "engine.rs"]
mod engine;
#[path = "gauge.rs"]
mod gauge;
#[path = "journal.rs"]
mod journal;
#[path = "manifest.rs"]
mod manifest;
#[path = "originals.rs"]
mod originals;
#[path = "paths.rs"]
mod paths;
#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;
use disk::{Basic, Version, Volume, fold, remove, round_up};
use engine::{Ctx, dispatch};
pub use gauge::Gauge;
use journal::{Done, Head, Journal, Line, Proof};
pub use journal::{
    HistoryPage, Left, Pending, RecoveryAction, forget, history, history_page, pending, recheck, resume,
    reviewed_action,
};
pub use manifest::{export_manifest, verify_manifest};
use originals::{finish, recheck_moves};
pub use paths::resolve_existing;

#[derive(Clone, Copy, Deserialize, Serialize, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Copy,
    Move,
    Test,
}
#[derive(Clone, Copy, Deserialize, Serialize, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Conflict {
    Skip,
    Both,
    Newer,
    Ask,
    Replace,
}
/// What becomes of the originals after a move. On one drive the first two are the same: a new name.
#[derive(Clone, Copy, Deserialize, Serialize, Debug, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Originals {
    #[default]
    Bin,
    Delete,
    Keep,
}
#[derive(Clone, Deserialize, Serialize, Debug)]
pub struct Job {
    pub sources: Vec<PathBuf>,
    pub destination: PathBuf,
    pub mode: Mode,
    pub conflict: Conflict,
    pub algorithm: String,
    pub workers: usize,
    #[serde(default)]
    pub expected: String,
    #[serde(default)]
    pub originals: Originals,
}
#[derive(Serialize, Clone, Debug)]
pub struct Entry {
    pub source: PathBuf,
    pub target: PathBuf,
    pub size: u64,
    pub status: String,
    pub hash: String,
    pub detail: String,
}
/// Moved, kept, and why something was kept.
#[derive(Default, Clone, Debug, Serialize)]
pub struct Farewell {
    pub gone: usize,
    pub kept: usize,
    pub why: String,
}
const RUNNING: u8 = 0;
const PAUSED: u8 = 1;
const STOPPED: u8 = 2;

/// Benchmark-only durations. Concurrent worker intervals can overlap.
#[derive(Default)]
pub struct Timings {
    pub setup_ns: AtomicU64,
    pub copy_ns: AtomicU64,
    pub flush_ns: AtomicU64,
    pub verify_ns: AtomicU64,
}

#[derive(Default)]
pub struct Control {
    #[cfg(test)]
    fault: Mutex<Option<Fault>>,
    state: AtomicU8,
    safety_error: std::sync::OnceLock<String>,
    parked: Mutex<usize>,
    wake: Condvar,
    pub timings: Option<Timings>,
    export: Mutex<Option<(PathBuf, String)>>,
    pub total: AtomicU64,
    pub count: AtomicUsize,
    pub bytes: AtomicU64,
    pub checked: AtomicU64,
    pub reused: AtomicU64,
    pub workers: AtomicUsize,
    pub complete: AtomicUsize,
    pub failed: AtomicUsize,
    pub skipped: AtomicUsize,
    pub current: Mutex<(String, String)>,
    pub log: Mutex<Vec<Entry>>,
    pub farewell: Mutex<Option<Farewell>>,
    /// How the drives answer.
    pub gauge: Arc<Gauge>,
}
fn issue(text: &'static str) -> io::Error {
    told(tr(text))
}
fn told(s: impl Into<String>) -> io::Error {
    io::Error::other(s.into())
}
/// What a stopped transfer ends with. The page knows it by this word and says it in its own language.
const STOPPED_BY_HAND: &str = "Stopped";
fn stopped() -> io::Error {
    told(STOPPED_BY_HAND)
}
impl Job {
    /// Whether the originals are to be gone afterwards. If not, a move is a copy, also
    /// on one drive: another name would take them away from their place.
    fn leaves(&self) -> bool {
        self.mode == Mode::Move && self.originals != Originals::Keep
    }
}
impl Control {
    pub fn profiled() -> Self {
        Self {
            timings: Some(Timings::default()),
            ..Self::default()
        }
    }
    fn measure<T>(&self, counter: fn(&Timings) -> &AtomicU64, work: impl FnOnce() -> T) -> T {
        let Some(t) = &self.timings else {
            return work();
        };
        let start = Instant::now();
        let result = work();
        counter(t).fetch_add(start.elapsed().as_nanos() as u64, Relaxed);
        result
    }

    pub fn set_paused(&self, paused: bool) {
        self.transition(if paused { PAUSED } else { RUNNING });
    }
    /// Number of threads currently waiting at a pause checkpoint.
    /// A pipelined copy can have more than one thread per file.
    pub fn paused_threads(&self) -> usize {
        *self.parked.lock().unwrap()
    }
    pub fn is_stopped(&self) -> bool {
        self.state.load(Acquire) == STOPPED
    }
    pub fn stop(&self) {
        self.transition(STOPPED);
    }
    fn stop_for_safety(&self, message: String) -> io::Error {
        let reason = self.safety_error.get_or_init(|| message);
        self.stop();
        told(reason.clone())
    }
    fn transition(&self, next: u8) {
        // Serialize the state change with entering the wait. Stop is terminal.
        let guard = self.parked.lock().unwrap();
        if self.state.load(Relaxed) == STOPPED {
            return;
        }
        self.state.store(next, Release);
        drop(guard);
        if next == STOPPED {
            self.gauge.stop();
        }
        if next != PAUSED {
            self.wake.notify_all();
        }
    }
    fn checkpoint(&self) -> io::Result<()> {
        match self.state.load(Acquire) {
            RUNNING => return Ok(()),
            STOPPED => return Err(stopped()),
            _ => {}
        }
        let mut waiting = self.parked.lock().unwrap();
        *waiting += 1;
        while self.state.load(Relaxed) == PAUSED {
            waiting = self.wake.wait(waiting).unwrap();
        }
        *waiting -= 1;
        if self.state.load(Relaxed) == STOPPED {
            return Err(stopped());
        }
        Ok(())
    }
    /// Ends a stage. A reason for stopping comes first.
    fn checkpoint_final(&self) -> io::Result<()> {
        match self.safety_error.get() {
            Some(reason) => Err(told(reason.clone())),
            None => self.checkpoint(),
        }
    }
    /// How much of the work is done, and how much there is in all. Every file
    /// counts more than its bytes: it has to be opened, named and closed, and for
    /// a small one that is nearly all of its time.
    pub fn progress(&self, verify: bool) -> (u64, u64) {
        const EACH: u64 = 1 << 20;
        let passes = if verify { 2 } else { 1 };
        let files = [&self.complete, &self.failed, &self.skipped]
            .iter()
            .map(|n| n.load(Relaxed) as u64)
            .sum::<u64>();
        let bytes = self.bytes.load(Relaxed) + if verify { self.checked.load(Relaxed) } else { 0 };
        let whole = (self.total.load(Relaxed) + self.count.load(Relaxed) as u64 * EACH) * passes;
        ((bytes + files * EACH * passes).min(whole), whole)
    }
    fn phase(&self, p: &Path, phase: &str) {
        *self.current.lock().unwrap() = (shown(p), phase.into());
    }
    fn record(&self, e: Entry) {
        match e.status.as_str() {
            "Failed" => &self.failed,
            "Skipped" => &self.skipped,
            _ => &self.complete,
        }
        .fetch_add(1, Relaxed);
        self.log.lock().unwrap().push(e)
    }
}

/// Faults a test can ask for.
#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Debug)]
enum Fault {
    /// One wrong byte on the drive, once.
    WrongOnce,
    /// The same, however often it is written.
    WrongAlways,
    Publish,
    BetweenRenames,
    /// Moved, and gone before that was written down.
    Unrecorded,
}
#[cfg(test)]
impl Control {
    fn with(fault: Fault) -> Self {
        Self {
            fault: Mutex::new(Some(fault)),
            ..Self::default()
        }
    }
    /// Changes a byte of a copy after it was written, as a bad drive would.
    fn tamper(&self, out: &disk::Direct, first: bool) -> io::Result<()> {
        let fault = *self.fault.lock().unwrap();
        if !(fault == Some(Fault::WrongAlways) || first && fault == Some(Fault::WrongOnce)) {
            return Ok(());
        }
        let size = out.0.metadata()?.len();
        let len = size.min(4096) as usize;
        let lane = disk::Lane::new(&Default::default())?;
        let mut page = disk::Block::new(4096)?;
        out.read(&lane, &mut page, 0, len)?;
        page[len / 2] ^= 1;
        out.write(&lane, &mut page, 0, len)?;
        out.0.set_len(size)?;
        out.0.sync_all()
    }
    fn trip(&self, at: Fault) -> io::Result<()> {
        let mut fault = self.fault.lock().unwrap();
        if *fault == Some(at) {
            *fault = None;
            return Err(io::Error::from_raw_os_error(5));
        }
        Ok(())
    }
}

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}
unsafe extern "C" {
    fn publish(file: *mut std::ffi::c_void, path: *const u16) -> u32;
    fn disk_kind(path: *const u16) -> i32;
}
/// Names an open file. Never replaces another one.
fn rename(f: &File, p: &Path) -> io::Result<()> {
    // SAFETY: an open handle and a zero-terminated path.
    match unsafe { publish(f.as_raw_handle(), wide(p).as_ptr()) } {
        0 => Ok(()),
        code => Err(io::Error::from_raw_os_error(code as _)),
    }
}
/// A path the way people write it.
fn shown(p: &Path) -> String {
    let s = p.display().to_string();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{rest}");
    }
    s.strip_prefix(r"\\?\").map_or(s.clone(), str::to_owned)
}
/// The same steps and words as in the window (`size` in ui/app.js): 1,024, as Windows counts.
fn size_text(n: u64) -> String {
    let (mut v, mut i) = (n as f64, 0);
    while v >= 1024.0 && i < 5 {
        v /= 1024.0;
        i += 1;
    }
    let units = [key("{n} B"), key("{n} KiB"), key("{n} MiB"), key("{n} GiB"), key("{n} TiB"), key("{n} PiB")];
    let v = if i > 0 && v < 100.0 { tenths(v) } else { format!("{v:.0}") };
    fill(units[i], &[("n", &v)])
}
/// Windows' errors in words that say what to do.
fn explain(e: &io::Error) -> String {
    let text = match e.raw_os_error() {
        Some(2 | 3) => key("It isn't there any more"),
        Some(5) => key("Windows doesn't allow access to it"),
        Some(19) => key("The drive is write-protected"),
        Some(23 | 483 | 1117) => {
            key("The drive couldn't read or write this part. It may be failing: back it up soon")
        }
        Some(32 | 33) => key("Another program is using it. Close that program and try again"),
        Some(39 | 112) => key("The drive is full"),
        Some(123) => key("The destination doesn't allow this name"),
        Some(206) => key("The name is too long for the destination"),
        Some(223) => key("The file is too large for the destination's format"),
        Some(21 | 55 | 59 | 64 | 121 | 433 | 1006 | 1167 | 1231 | 1392 | 1617) => {
            key("The drive isn't reachable any more")
        }
        _ => return e.to_string(),
    };
    tr(text).into()
}
/// Errors that would hit every file after this one, too.
fn hopeless(e: &io::Error) -> Option<&'static str> {
    match e.raw_os_error()? {
        39 | 112 => Some(tr("The drive is full. Make room and resume the transfer in Recovery")),
        21 | 55 | 59 | 64 | 433 | 1167 | 1231 | 1617 => {
            Some(tr("The drive was disconnected. Connect it and resume the transfer in Recovery"))
        }
        _ => None,
    }
}
fn plain(m: &fs::Metadata) -> io::Result<()> {
    const ONLINE_ONLY: u32 = 0x0044_0000 | FILE_ATTRIBUTE_OFFLINE;
    let a = m.file_attributes();
    if a & ONLINE_ONLY != 0 {
        return Err(issue(
            "This is only online. Open it once so that it is on this PC",
        ));
    }
    if a & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(issue(
            "This is a link to another place. Choose what it leads to",
        ));
    }
    if a & FILE_ATTRIBUTE_ENCRYPTED != 0 {
        return Err(issue(
            "Windows encrypted this for your account. A copy would lose that protection. Use Explorer for it",
        ));
    }
    Ok(())
}
fn open(p: &Path, delete: bool) -> io::Result<File> {
    let f = OpenOptions::new()
        .access_mode(0x8000_0000 | if delete { DELETE } else { 0 })
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_SEQUENTIAL_SCAN | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(p)?;
    plain(&f.metadata()?)?;
    Ok(f)
}
/// Keeps a folder in its place. Without FILE_LIST_DIRECTORY Windows would ignore
/// that others may not rename or remove it.
fn guard_dir(path: &Path) -> io::Result<File> {
    let f = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES | FILE_LIST_DIRECTORY)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let m = f.metadata()?;
    plain(&m)?;
    if !m.is_dir() {
        return Err(issue("Expected a folder"));
    }
    Ok(f)
}
static ID: AtomicU64 = AtomicU64::new(1);
fn unique(p: &Path, tag: &str) -> PathBuf {
    let id = ID.fetch_add(1, Relaxed);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let trailer = format!(".hikyaku-{stamp:x}-{id}-{tag}");
    let mut name = p.file_name().expect("always has a name").to_owned();
    // Linux-based network drives count bytes.
    if name.encode_wide().count() + trailer.len() > 255
        || name.to_string_lossy().len() + trailer.len() > 255
    {
        name = format!(
            "{:016x}",
            xxhash_rust::xxh3::xxh3_64(p.to_string_lossy().as_bytes())
        )
        .into()
    }
    name.push(trailer);
    p.with_file_name(name)
}
fn numbered(p: &Path, n: usize) -> PathBuf {
    let mut name = p.file_stem().expect("always has a name").to_owned();
    name.push(format!(" ({n})"));
    if let Some(ext) = p.extension() {
        name.push(".");
        name.push(ext)
    }
    p.with_file_name(name)
}
fn compare(a: &str, b: &str) -> io::Result<()> {
    if !a.eq_ignore_ascii_case(b) {
        return Err(told(fill(
            "The checksum doesn't match. Expected {a}, read {b}",
            &[("a", &a), ("b", &b)],
        )));
    }
    Ok(())
}
/// Keeps the PC from falling asleep in the middle of a transfer.
struct Awake;
impl Awake {
    fn new() -> Self {
        use windows_sys::Win32::System::Power::*;
        // SAFETY: a plain request for this thread.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
        Self
    }
}
impl Drop for Awake {
    fn drop(&mut self) {
        use windows_sys::Win32::System::Power::*;
        // SAFETY: as above.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
struct Item {
    src: PathBuf,
    /// Below the destination folder.
    rel: PathBuf,
    len: u64,
    /// When the original was last changed. With its size it tells a file that was moved right before an interruption.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    modified: Option<i64>,
    /// The file that may be replaced, as it was when the question was asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    approved: Option<Version>,
    /// For checking: what must be found.
    #[serde(skip)]
    proof: Option<Proof>,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
struct Folder {
    src: PathBuf,
    rel: PathBuf,
    basic: Basic,
    /// Made by this transfer.
    new: bool,
}
struct Problem {
    src: PathBuf,
    target: PathBuf,
    why: String,
}
struct Plan<'a> {
    ctrl: &'a Control,
    test: bool,
    root: PathBuf,
    items: Vec<Item>,
    /// For each item: its folder at the destination existed before.
    beside: Vec<bool>,
    folders: Vec<Folder>,
    problems: Vec<Problem>,
}
impl<'a> Plan<'a> {
    fn new(ctrl: &'a Control, root: PathBuf) -> Self {
        Self {
            ctrl,
            test: root.as_os_str().is_empty(),
            root,
            items: vec![],
            beside: vec![],
            folders: vec![],
            problems: vec![],
        }
    }
    fn problem(&mut self, src: PathBuf, rel: &Path, why: String) {
        self.problems.push(Problem {
            src,
            target: if self.test {
                PathBuf::new()
            } else {
                self.root.join(rel)
            },
            why,
        });
    }
    fn file(&mut self, src: PathBuf, rel: PathBuf, m: &fs::Metadata, beside: bool) {
        let len = m.len();
        self.ctrl.total.fetch_add(len, Relaxed);
        self.ctrl.count.fetch_add(1, Relaxed);
        self.beside.push(beside);
        self.items.push(Item {
            src,
            rel,
            len,
            modified: Some(m.last_write_time() as i64),
            approved: None,
            proof: None,
        });
    }
    /// Lists everything below one chosen item. What can't be copied is noted and
    /// doesn't keep the rest from being copied.
    fn walk(&mut self, src: PathBuf, rel: PathBuf) -> io::Result<()> {
        let m = match fs::symlink_metadata(&src).and_then(|m| plain(&m).map(|_| m)) {
            Ok(m) => m,
            Err(e) => {
                self.problem(src, &rel, explain(&e));
                return Ok(());
            }
        };
        if m.is_file() {
            self.file(src, rel, &m, true);
            return Ok(());
        }
        let mut pending = vec![(src, rel, Basic::of(&m), true)];
        while let Some((src, rel, basic, beside)) = pending.pop() {
            self.ctrl.checkpoint()?;
            let mut new = true;
            if !self.test {
                if beside {
                    let target = self.root.join(&rel);
                    match fs::symlink_metadata(&target) {
                        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                        Err(e) => {
                            self.problem(src, &rel, explain(&e));
                            continue;
                        }
                        Ok(m) if m.is_dir() && plain(&m).is_ok() => new = false,
                        Ok(_) => {
                            self.problem(
                                src,
                                &rel,
                                tr("A file or a link with this folder's name is already there").into(),
                            );
                            continue;
                        }
                    }
                }
                self.folders.push(Folder {
                    src: src.clone(),
                    rel: rel.clone(),
                    basic,
                    new,
                });
            }
            let children = match fs::read_dir(&src) {
                Ok(c) => c,
                Err(e) => {
                    self.problem(src, &rel, explain(&e));
                    continue;
                }
            };
            let mut names = HashSet::new();
            for child in children {
                let child = match child.and_then(|c| c.metadata().map(|m| (c, m))) {
                    Ok(c) => c,
                    Err(e) => {
                        self.problem(src.clone(), &rel, explain(&e));
                        break;
                    }
                };
                let (child, m) = child;
                let (path, name) = (child.path(), child.file_name());
                let to = if self.test {
                    PathBuf::new()
                } else {
                    rel.join(&name)
                };
                if name.to_str().is_none() {
                    self.problem(
                        path,
                        &to,
                        tr("The name has characters that can't be read. Rename it first").into(),
                    );
                } else if let Err(e) = plain(&m) {
                    self.problem(path, &to, explain(&e));
                } else if !self.test && !names.insert(fold(name.encode_wide())) {
                    self.problem(
                        path,
                        &to,
                        tr("Another one here has the same name apart from capital letters").into(),
                    );
                } else if m.is_dir() {
                    pending.push((path, to, Basic::of(&m), !new));
                } else {
                    self.file(path, to, &m, !new);
                }
            }
        }
        Ok(())
    }
    fn report(&mut self) {
        for p in std::mem::take(&mut self.problems) {
            self.ctrl.count.fetch_add(1, Relaxed);
            self.ctrl.record(Entry {
                source: p.src,
                target: p.target,
                size: 0,
                status: "Failed".into(),
                hash: String::new(),
                detail: p.why,
            });
        }
    }
}
pub fn run(job: &Job, c: &Control) -> io::Result<Duration> {
    prepare(job, c, None, None)
}
pub fn run_saved(job: &Job, c: &Control, dir: &Path) -> io::Result<Duration> {
    prepare(job, c, Some(dir), None)
}
#[derive(Serialize, Debug)]
pub struct Collision {
    pub source: PathBuf,
    pub target: PathBuf,
    pub incoming: u64,
    pub existing: u64,
}
type Resolver<'a> = dyn Fn(&[Collision]) -> io::Result<Conflict> + 'a;
pub fn run_interactive(
    job: &Job,
    c: &Control,
    dir: &Path,
    resolve: &Resolver<'_>,
) -> io::Result<Duration> {
    prepare(job, c, Some(dir), Some(resolve))
}
/// Whether `a` is `b` or inside it.
fn below(a: &Path, b: &Path) -> bool {
    let (a, b) = (
        fold(a.as_os_str().encode_wide()),
        fold(b.as_os_str().encode_wide()),
    );
    let slash = b'\\' as u16;
    a == b
        || a.strip_prefix(&b[..])
            .is_some_and(|s| s.first() == Some(&slash) || b.last() == Some(&slash))
}
fn free_name(path: &Path) -> io::Result<PathBuf> {
    let mut n = 2;
    loop {
        let p = numbered(path, n);
        if fs::symlink_metadata(&p).is_err_and(|e| e.kind() == io::ErrorKind::NotFound) {
            return Ok(p);
        }
        n += 1;
    }
}
fn prepare(
    job: &Job,
    c: &Control,
    dir: Option<&Path>,
    resolve: Option<&Resolver<'_>>,
) -> io::Result<Duration> {
    let started = Instant::now();
    let _awake = Awake::new();
    let test = job.mode == Mode::Test;
    let moving = job.mode == Mode::Move;
    if job.sources.is_empty() {
        return Err(issue("Choose files or folders"));
    }
    if !NAMES.contains(&job.algorithm.as_str())
        && (job.algorithm != "Off" || job.mode != Mode::Copy)
    {
        return Err(issue("Choose how to check the files"));
    }
    if job.conflict == Conflict::Replace {
        return Err(issue("Replacing needs a look at the files first"));
    }
    if !job.expected.is_empty()
        && (!test
            || job.expected.len() != hasher(&job.algorithm, false).finish().len()
            || !job.expected.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err(issue(
            "This checksum doesn't belong to the chosen algorithm",
        ));
    }
    let root = if test {
        PathBuf::new()
    } else {
        if job.destination.as_os_str().is_empty() {
            return Err(issue("Select a destination"));
        }
        resolve_existing(&job.destination).map_err(|e| {
            io::Error::new(
                e.kind(),
                fill(
                    "The destination {folder} can't be opened. Nothing was copied. {why}",
                    &[("folder", &shown(&job.destination)), ("why", &explain(&e))],
                ),
            )
        })?
    };
    let _guard = if test { None } else { Some(guard_dir(&root)?) };
    let mut plan = Plan::new(c, root.clone());
    // Where each chosen item goes.
    let mut roots: Vec<(PathBuf, PathBuf)> = vec![];
    let mut names = HashSet::new();
    for p in &job.sources {
        let real = match fs::symlink_metadata(p)
            .and_then(|m| plain(&m))
            .and_then(|_| resolve_existing(p))
        {
            Ok(real) => real,
            Err(e) => {
                plan.problem(
                    p.clone(),
                    Path::new(p.file_name().unwrap_or_default()),
                    explain(&e),
                );
                continue;
            }
        };
        let Some(name) = real.file_name() else {
            return Err(issue("Select items inside a drive"));
        };
        if roots
            .iter()
            .any(|(q, _)| below(&real, q) || below(q, &real))
        {
            return Err(issue(
                "One of the chosen items is inside another one. Choose it only once",
            ));
        }
        let mut rel = PathBuf::from(name);
        if !test {
            if below(&root, &real) {
                return Err(issue("A folder can't be copied into itself"));
            }
            let target = root.join(name);
            if below(&target, &real) {
                if moving {
                    return Err(issue("It is already in this folder"));
                }
                // A copy beside the original gets the next free number.
                rel = free_name(&target)?
                    .file_name()
                    .expect("always has a name")
                    .into();
            }
            if !names.insert(fold(rel.as_os_str().encode_wide())) {
                if job.conflict != Conflict::Both {
                    return Err(told(fill(
                        "Two of the chosen items are called {name}. Choose Keep both, or copy them one after the other",
                        &[("name", &rel.display())],
                    )));
                }
                let mut n = 2;
                let first = rel.clone();
                loop {
                    rel = numbered(&first, n);
                    if names.insert(fold(rel.as_os_str().encode_wide())) {
                        break;
                    }
                    n += 1;
                }
            }
        }
        roots.push((real, rel));
    }
    for (src, rel) in &roots {
        let target = root.join(rel);
        if !test && roots.iter().any(|(p, _)| p != src && below(&target, p)) {
            return Err(issue("The destination is one of the chosen items"));
        }
    }
    let volume = if test { None } else { Some(Volume::of(&root)?) };
    // On one drive a whole folder moves by changing its name.
    let mut whole = vec![];
    // Where the files of each chosen item begin, and whether they lie on the destination's drive. All below one item
    // lie on the drive of that item, as no link is followed: asked for each folder, 69,000 of them took minutes.
    let mut spans = vec![];
    for (src, rel) in &roots {
        c.phase(src, tr("Looking through"));
        let near = job.leaves()
            && volume.as_ref().is_some_and(|v| {
                src.parent()
                    .is_some_and(|p| Volume::of(p).is_ok_and(|s| s.same(v)))
            });
        spans.push((plan.items.len(), near));
        if near
            && fs::symlink_metadata(root.join(rel))
                .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
        {
            whole.push((src.clone(), rel.clone()));
        } else {
            plan.walk(src.clone(), rel.clone())?;
        }
    }
    if !job.expected.is_empty() && plan.items.len() != 1 {
        return Err(issue("One checksum can only belong to one file"));
    }
    let mut resolved = job.clone();
    let mut taken = vec![false; plan.items.len()];
    if !test {
        let mut collisions = vec![];
        for (i, item) in plan.items.iter_mut().enumerate() {
            if !plan.beside[i] {
                continue;
            }
            c.checkpoint()?;
            let target = root.join(&item.rel);
            match fs::symlink_metadata(&target) {
                Ok(m) if m.is_file() => {
                    taken[i] = true;
                    if job.conflict == Conflict::Ask {
                        // One in use can still be skipped or numbered.
                        item.approved = open(&target, false).and_then(|f| Version::of(&f)).ok();
                        collisions.push(Collision {
                            source: item.src.clone(),
                            target,
                            incoming: item.len,
                            existing: item.approved.map_or(m.len(), |v| v.size),
                        });
                    }
                }
                // Reported when its turn comes.
                _ => (),
            }
        }
        if job.conflict == Conflict::Ask {
            resolved.conflict = if collisions.is_empty() {
                Conflict::Skip
            } else {
                c.checkpoint()?;
                c.phase(&root, tr("Waiting for your choice"));
                resolve.ok_or_else(|| issue("Files with these names are already there"))?(
                    &collisions,
                )?
            };
            if resolved.conflict == Conflict::Ask {
                return Err(stopped());
            }
        }
    }
    let replacing = matches!(resolved.conflict, Conflict::Replace | Conflict::Newer);
    if replacing && job.algorithm == "Off" {
        return Err(issue("Files are only replaced by checked copies"));
    }
    c.checkpoint()?;
    if let Some(v) = &volume
        && let Some(free) = v.free
    {
        // Files on the destination's own drive only get another name.
        let (mut needed, mut near, mut spans) = (0, false, spans.iter().peekable());
        for (i, (item, taken)) in plan.items.iter().zip(&taken).enumerate() {
            while let Some((_, n)) = spans.next_if(|(first, _)| *first <= i) {
                near = *n;
            }
            if !near && !(*taken && resolved.conflict == Conflict::Skip) {
                needed += round_up(item.len);
            }
        }
        if needed > free {
            return Err(told(fill(
                "There isn't enough room: {needed} needed, {free} free. Nothing was copied",
                &[("needed", &size_text(needed)), ("free", &size_text(free))],
            )));
        }
    }
    let job = &resolved;
    plan.report();
    let kept = kept_folder();
    let items = plan.items.into_iter().enumerate().collect::<Vec<_>>();
    let folders = plan.folders;
    let journal = match dir {
        Some(dir) if !test && !items.is_empty() => {
            let head = Head {
                format: journal::FORMAT,
                job: job.clone(),
                root: root.clone(),
                volume: volume.as_ref().map_or(0, |v| v.serial),
                kept: kept.clone(),
            };
            let plain = items.iter().map(|(_, i)| i.clone()).collect::<Vec<_>>();
            Some(Journal::start(dir, head, &plain, &folders)?)
        }
        _ => None,
    };
    let ctx = Ctx::new(job, c, journal.as_ref(), root.clone(), kept)?;
    if let Some(t) = &c.timings {
        t.setup_ns
            .store(started.elapsed().as_nanos() as u64, Relaxed);
    }
    move_whole(&ctx, &whole);
    make_folders(&ctx, &folders);
    dispatch(&ctx, &items)?;
    finish(&ctx, &folders)?;
    if job.algorithm != "Off"
        && c.failed.load(Relaxed) == 0
        && c.skipped.load(Relaxed) == 0
        && whole.is_empty()
        && !items.is_empty()
    {
        let base = if !test {
            Some(root)
        } else if roots.len() == 1 && roots[0].0.is_dir() {
            Some(roots[0].0.clone())
        } else {
            items[0].1.src.parent().map(Path::to_path_buf)
        };
        if let Some(base) = base {
            *c.export.lock().unwrap() = Some((base, job.algorithm.clone()));
        }
    }
    Ok(started.elapsed())
}
fn kept_folder() -> String {
    let mut t = windows_sys::Win32::Foundation::SYSTEMTIME::default();
    // SAFETY: fills our own structure.
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    format!(
        "Replaced files {:04}-{:02}-{:02} {:02}.{:02}.{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}
fn move_whole(ctx: &Ctx, whole: &[(PathBuf, PathBuf)]) {
    for (src, rel) in whole {
        if ctx.c.checkpoint().is_err() {
            return;
        }
        ctx.c.count.fetch_add(1, Relaxed);
        let target = ctx.root.join(rel);
        let result = OpenOptions::new()
            .access_mode(DELETE | FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(src)
            .and_then(|f| {
                let m = f.metadata()?;
                plain(&m)?;
                rename(&f, &target)?;
                Ok(m)
            });
        let (status, size, detail) = match result {
            Ok(m) => (
                "Moved",
                if m.is_file() { m.len() } else { 0 },
                tr("Moved in one step, nothing had to be copied.").to_owned(),
            ),
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32)) => (
                "Failed",
                0,
                tr("Something in it is open in another program. It was left where it is").into(),
            ),
            Err(e) => ("Failed", 0, explain(&e)),
        };
        ctx.c.record(Entry {
            source: src.clone(),
            target,
            size,
            status: status.into(),
            hash: String::new(),
            detail,
        });
    }
}
/// Makes the folders. One that can't be made shows in the files that go there.
fn make_folders(ctx: &Ctx, folders: &[Folder]) {
    for f in folders.iter().filter(|f| f.new) {
        let path = ctx.root.join(&f.rel);
        if let Err(e) = fs::create_dir(&path)
            && e.kind() != io::ErrorKind::AlreadyExists
        {
            ctx.c.count.fetch_add(1, Relaxed);
            ctx.c.record(Entry {
                source: f.src.clone(),
                target: path,
                size: 0,
                status: "Failed".into(),
                hash: String::new(),
                detail: sentences(&[tr("The folder couldn't be made."), &explain(&e)]),
            });
        }
    }
}
