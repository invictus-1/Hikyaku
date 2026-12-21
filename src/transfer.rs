use crate::hash::{NAMES, hasher};
use serde::{Deserialize, Serialize};
use std::os::windows::fs::FileTimesExt;
use std::{
    collections::HashSet,
    fs::{self, File, FileTimes, OpenOptions},
    io::{self, Read, Seek, Write},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
    sync::{
        Condvar, Mutex,
        atomic::{
            AtomicU8, AtomicU64, AtomicUsize,
            Ordering::{Acquire, Relaxed, Release},
        },
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{Foundation::INVALID_HANDLE_VALUE, Storage::FileSystem::*};
#[cfg(test)]
#[path = "control_tests.rs"]
mod control_tests;
#[path = "journal.rs"]
mod journal;
#[path = "manifest.rs"]
mod manifest;
#[path = "paths.rs"]
mod paths;
pub use paths::resolve_existing;
#[cfg(test)]
#[path = "replacement_tests.rs"]
mod replacement_tests;
use journal::{Event, Journal, Proof, State};
pub use journal::{
    HistoryPage, Pending, RecoveryAction, history, history_page, inspect_interrupted, pending,
    recheck, resume, reviewed_action,
};
pub use manifest::{export_manifest, verify_manifest};

#[derive(Clone, Deserialize, Serialize, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Copy,
    Move,
    Test,
}
#[derive(Clone, Deserialize, Serialize, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Conflict {
    Skip,
    Both,
    Newer,
    Ask,
    Replace,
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
    corrupt_before_readback: std::sync::atomic::AtomicBool,
    #[cfg(test)]
    fault: Option<replacement_tests::Fault>,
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
}
fn issue(s: impl Into<String>) -> io::Error {
    io::Error::other(s.into())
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
        issue(reason.clone())
    }
    fn transition(&self, next: u8) {
        // Serialize the state change with entering the wait. Stop is terminal.
        let guard = self.parked.lock().unwrap();
        if self.state.load(Relaxed) == STOPPED {
            return;
        }
        self.state.store(next, Release);
        drop(guard);
        if next != PAUSED {
            self.wake.notify_all();
        }
    }
    fn checkpoint(&self) -> io::Result<()> {
        match self.state.load(Acquire) {
            RUNNING => return Ok(()),
            STOPPED => return Err(issue("Stopped")),
            _ => {}
        }
        let mut waiting = self.parked.lock().unwrap();
        *waiting += 1;
        while self.state.load(Relaxed) == PAUSED {
            waiting = self.wake.wait(waiting).unwrap();
        }
        *waiting -= 1;
        if self.state.load(Relaxed) == STOPPED {
            return Err(issue("Stopped"));
        }
        Ok(())
    }
    fn phase(&self, p: &Path, phase: &str) {
        *self.current.lock().unwrap() = (p.display().to_string(), phase.into());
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
fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}
unsafe extern "C" {
    fn publish(file: *mut std::ffi::c_void, path: *const u16) -> u32;
    fn disk_kind(path: *const u16) -> i32;
}
fn rename(f: &File, p: &Path) -> io::Result<()> {
    let r = unsafe { publish(f.as_raw_handle(), wide(p).as_ptr()) };
    if r == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(r as _))
    }
}
fn plain(m: &fs::Metadata) -> io::Result<()> {
    if m.file_attributes()
        & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_ENCRYPTED | FILE_ATTRIBUTE_OFFLINE)
        != 0
    {
        return Err(issue(
            "Link, offline or EFS-encrypted item. Use Explorer for this item.",
        ));
    }
    Ok(())
}
fn open(p: &Path, moving: bool) -> io::Result<File> {
    let f = OpenOptions::new()
        .access_mode(0x80000000 | if moving { DELETE } else { 0 })
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_SEQUENTIAL_SCAN | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(p)?;
    plain(&f.metadata()?)?;
    Ok(f)
}
// Hold directory handles without FILE_SHARE_DELETE through publication.
fn guard_dir(path: &Path) -> io::Result<File> {
    let f = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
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
// A fixed, aligned FILE_STREAM_INFO buffer for the common single ::$DATA
// record. Do not walk offsets or interpret partial results on overflow.
#[repr(C, align(8))]
#[derive(Default)]
struct StreamProbe {
    next: u32,
    name_bytes: u32,
    size: i64,
    allocated: i64,
    name: [u16; 32],
}
const _: () = {
    use std::mem::offset_of;
    assert!(offset_of!(StreamProbe, next) == offset_of!(FILE_STREAM_INFO, NextEntryOffset));
    assert!(offset_of!(StreamProbe, name_bytes) == offset_of!(FILE_STREAM_INFO, StreamNameLength));
    assert!(offset_of!(StreamProbe, size) == offset_of!(FILE_STREAM_INFO, StreamSize));
    assert!(offset_of!(StreamProbe, name) == offset_of!(FILE_STREAM_INFO, StreamName));
};
impl StreamProbe {
    fn unnamed_only(&self, expected: u64) -> bool {
        self.next == 0
            && self.size >= 0
            && self.size as u64 == expected
            && self.name_bytes == 14
            && self.name[..7].iter().copied().eq("::$DATA".encode_utf16())
    }
}
fn only_default_stream(file: &File, expected: u64) -> bool {
    let mut probe = StreamProbe::default();
    // SAFETY: the handle remains open throughout the call. The stack buffer
    // is 8-byte aligned and all bit patterns are valid for its integer fields.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileStreamInfo,
            std::ptr::from_mut(&mut probe).cast(),
            std::mem::size_of::<StreamProbe>() as u32,
        )
    };
    ok != 0 && probe.unnamed_only(expected)
}
#[test]
fn stream_probe_requires_one_complete_unnamed_record() {
    let mut probe = StreamProbe {
        size: 42,
        name_bytes: 14,
        ..Default::default()
    };
    for (slot, unit) in probe.name.iter_mut().zip("::$DATA".encode_utf16()) {
        *slot = unit;
    }
    assert!(probe.unnamed_only(42));
    assert!(!probe.unnamed_only(41));
    probe.next = 40;
    assert!(!probe.unnamed_only(42));
    probe.next = 0;
    for length in [0, 7, 12, 13, 15, 16, u32::MAX] {
        probe.name_bytes = length;
        assert!(!probe.unnamed_only(42));
    }
    probe.name_bytes = 14;
    probe.name[1] = b'a' as u16;
    assert!(!probe.unnamed_only(42));
}
#[test]
fn stream_probe_defers_to_enumeration_for_extra_streams() {
    let root = PathBuf::from("local").join(format!(
        "stream-probe-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let p = root.join("ordinary.bin");
    File::create_new(&p).unwrap().write_all(b"content").unwrap();
    assert!(only_default_stream(&open(&p, false).unwrap(), 7));
    for i in 1..=12 {
        File::create_new(stream_path(&p, &format!(":note{i}")))
            .unwrap()
            .write_all(b"note")
            .unwrap();
        assert!(!only_default_stream(&open(&p, false).unwrap(), 7));
        assert_eq!(streams(&p).unwrap().len(), i);
    }
}
fn streams(p: &Path) -> io::Result<Vec<String>> {
    let mut data = WIN32_FIND_STREAM_DATA::default();
    let mut names = vec![];
    unsafe {
        let h = FindFirstStreamW(
            wide(p).as_ptr(),
            0,
            (&mut data as *mut WIN32_FIND_STREAM_DATA).cast(),
            0,
        );
        if h == INVALID_HANDLE_VALUE {
            let err = io::Error::last_os_error();
            return if matches!(err.raw_os_error(), Some(1 | 38 | 50 | 87)) {
                Ok(names)
            } else {
                Err(err)
            };
        }
        loop {
            let end = data
                .cStreamName
                .iter()
                .position(|&v| v == 0)
                .unwrap_or(data.cStreamName.len());
            let s = String::from_utf16(&data.cStreamName[..end]);
            if let Ok(s) = s {
                if s != "::$DATA" {
                    names.push(s)
                }
            } else {
                FindClose(h);
                return Err(issue("Unsupported stream name"));
            }
            if FindNextStreamW(h, (&mut data as *mut WIN32_FIND_STREAM_DATA).cast()) == 0 {
                let err = io::Error::last_os_error();
                FindClose(h);
                if err.raw_os_error() != Some(38) {
                    return Err(err);
                }
                break;
            }
        }
    }
    Ok(names)
}
fn stream_path(path: &Path, name: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(name);
    s.into()
}
static ID: AtomicU64 = AtomicU64::new(1);
fn unique(p: &Path, tag: &str) -> PathBuf {
    let id = ID.fetch_add(1, Relaxed);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let trailer = format!(".hikyaku-{stamp:x}-{id}-{tag}");
    let mut name = p.file_name().unwrap().to_owned();
    if name.encode_wide().count() + trailer.len() > 255 {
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
    let mut name = p.file_stem().unwrap().to_owned();
    name.push(format!(" ({n})"));
    if let Some(ext) = p.extension() {
        name.push(".");
        name.push(ext)
    }
    p.with_file_name(name)
}
fn normalized(path: &Path) -> String {
    path.to_string_lossy().to_uppercase()
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
struct SourceVersion {
    file: u64,
    volume: u32,
    changed: i64,
}

impl SourceVersion {
    fn read(file: &File) -> io::Result<Self> {
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        let mut basic = FILE_BASIC_INFO::default();
        // Take both readings from the same open file, never from a second path lookup.
        unsafe {
            if GetFileInformationByHandle(file.as_raw_handle(), &mut info) == 0
                || GetFileInformationByHandleEx(
                    file.as_raw_handle(),
                    FileBasicInfo,
                    (&mut basic as *mut FILE_BASIC_INFO).cast(),
                    std::mem::size_of::<FILE_BASIC_INFO>() as u32,
                ) == 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        let file = ((info.nFileIndexHigh as u64) << 32) | info.nFileIndexLow as u64;
        if file == 0 {
            return Err(issue("Windows did not supply a source file ID"));
        }
        Ok(Self {
            file,
            volume: info.dwVolumeSerialNumber,
            changed: basic.ChangeTime,
        })
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Item {
    src: PathBuf,
    dst: PathBuf,
    len: u64,
    modified: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_version: Option<SourceVersion>,
    #[serde(default)]
    approved: Option<(u64, u64)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    approved_id: Option<(u64, u32)>,
}
struct Plan<'a> {
    job: &'a Job,
    ctrl: &'a Control,
    items: Vec<Item>,
    locks: Vec<File>,
    reserved: HashSet<String>,
}
impl Plan<'_> {
    fn walk(&mut self, root: PathBuf, dest: PathBuf) -> io::Result<()> {
        let test = matches!(self.job.mode, Mode::Test);
        let mut pending = vec![(root, dest)];
        while let Some((src, mut dst)) = pending.pop() {
            self.ctrl.checkpoint()?;
            let m = fs::symlink_metadata(&src)?;
            plain(&m)?;
            if src.to_str().is_none() {
                return Err(issue("Unsupported path encoding"));
            }
            if !test {
                let key = normalized(&dst);
                if !self.reserved.insert(key) {
                    if !matches!(self.job.conflict, Conflict::Both) {
                        return Err(issue(
                            "Multiple sources have the same target. Select Keep both.",
                        ));
                    }
                    let mut i = 2;
                    while !self.reserved.insert(normalized(&numbered(&dst, i))) {
                        i += 1
                    }
                    dst = numbered(&dst, i);
                }
            }
            if m.is_dir() {
                self.locks.push(guard_dir(&src)?);
                if !test {
                    if !dst.try_exists()? {
                        fs::create_dir(&dst)?
                    }
                    self.locks.push(guard_dir(&dst)?);
                }
                for child in fs::read_dir(&src)? {
                    let child = child?;
                    pending.push((child.path(), dst.join(child.file_name())))
                }
            } else if m.is_file() {
                self.ctrl.total.fetch_add(m.len(), Relaxed);
                self.ctrl.count.fetch_add(1, Relaxed);
                self.items.push(Item {
                    source_version: if matches!(self.job.mode, Mode::Move) {
                        open(&src, false)
                            .and_then(|file| SourceVersion::read(&file))
                            .ok()
                    } else {
                        None
                    },
                    src,
                    dst,
                    len: m.len(),
                    modified: m.last_write_time(),
                    approved: None,
                    approved_id: None,
                });
            } else {
                return Err(issue("Unsupported source"));
            }
        }
        Ok(())
    }
}
pub fn run(job: &Job, c: &Control) -> io::Result<Duration> {
    prepare(job, c, None, None)
}
pub fn run_saved(job: &Job, c: &Control, dir: &Path) -> io::Result<Duration> {
    prepare(job, c, Some(dir), None)
}
#[derive(Serialize)]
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
fn prepare(
    job: &Job,
    c: &Control,
    dir: Option<&Path>,
    resolve: Option<&Resolver<'_>>,
) -> io::Result<Duration> {
    let started = Instant::now();
    let test = matches!(job.mode, Mode::Test);
    if job.sources.is_empty() {
        return Err(issue("Choose files or folders"));
    }
    if !NAMES.contains(&job.algorithm.as_str())
        && (job.algorithm != "Off" || !matches!(job.mode, Mode::Copy))
    {
        return Err(issue("Choose a verification algorithm"));
    }
    if !job.expected.is_empty()
        && (!test
            || job.expected.len() != hasher(&job.algorithm, false).finish().len()
            || !job.expected.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err(issue("Check the expected checksum and algorithm"));
    }
    let mut plan = Plan {
        job,
        ctrl: c,
        items: vec![],
        locks: vec![],
        reserved: HashSet::new(),
    };
    let target = if test {
        PathBuf::new()
    } else {
        if job.destination.as_os_str().is_empty() {
            return Err(issue("Select a destination"));
        }
        let d = resolve_existing(&job.destination).map_err(|error| {
            io::Error::new(
                error.kind(),
                format!(
                    "Cannot verify the destination folder {}. No transfer started. {error}",
                    job.destination.display()
                ),
            )
        })?;
        plan.locks.push(guard_dir(&d)?);
        d
    };
    let mut roots = vec![];
    let below = |a: &str, b: &str| a == b || a.strip_prefix(b).is_some_and(|s| s.starts_with('\\'));
    for p in &job.sources {
        plain(&fs::symlink_metadata(p)?)?;
        let p = resolve_existing(p)?;
        let Some(name) = p.file_name() else {
            return Err(issue("Select items inside a drive"));
        };
        let lower = normalized(&p);
        if !test
            && (below(&normalized(&target), &lower)
                || normalized(&target.join(name)) == lower
                    && !(matches!(job.conflict, Conflict::Both | Conflict::Ask)
                        && matches!(job.mode, Mode::Copy)))
        {
            return Err(issue(
                "Choose a destination outside the source or keep both for a duplicate file",
            ));
        }
        if roots.iter().any(|(q, _): &(PathBuf, PathBuf)| {
            below(&lower, &normalized(q)) || below(&normalized(q), &lower)
        }) {
            return Err(issue("Overlapping sources. Select each tree once."));
        }
        roots.push((p.clone(), target.join(name)));
    }
    if !test {
        for (src, dst) in &roots {
            for (p, _) in &roots {
                if (p != src || src.is_dir()) && below(&normalized(p), &normalized(dst)) {
                    return Err(issue("A target overlaps a selected source"));
                }
            }
        }
    }
    for (src, dst) in &roots {
        c.phase(src, "Scanning");
        plan.walk(src.clone(), dst.clone())?;
    }
    if !job.expected.is_empty() && plan.items.len() != 1 {
        return Err(issue("An expected checksum requires exactly one file"));
    }
    plan.items
        .sort_unstable_by_key(|i| std::cmp::Reverse(i.len));
    let mut resolved = job.clone();
    if matches!(job.conflict, Conflict::Replace) {
        return Err(issue("Replacement requires conflict review"));
    }
    if !test && matches!(job.conflict, Conflict::Ask | Conflict::Newer) {
        let mut collisions = vec![];
        for item in &mut plan.items {
            c.checkpoint()?;
            let existing = match fs::symlink_metadata(&item.dst) {
                Ok(m) => m,
                Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
                Err(err) => return Err(err),
            };
            plain(&existing)?;
            if !existing.is_file() {
                return Err(issue("A folder occupies the destination"));
            }
            // Capture metadata and identity from the same handle. A locked file
            // can still be skipped or numbered, but cannot be approved for replacement.
            let reviewed = open(&item.dst, false).ok();
            let existing = match &reviewed {
                Some(file) => file.metadata()?,
                None => existing,
            };
            item.approved = Some((existing.len(), existing.last_write_time()));
            item.approved_id = reviewed.as_ref().and_then(|f| identity(f).ok());
            if !matches!(job.mode, Mode::Move) {
                item.source_version = open(&item.src, false)
                    .and_then(|file| SourceVersion::read(&file))
                    .ok();
            }
            if matches!(job.conflict, Conflict::Newer) {
                continue;
            }
            collisions.push(Collision {
                source: item.src.clone(),
                target: item.dst.clone(),
                incoming: item.len,
                existing: existing.len(),
            });
        }
        resolved.conflict = if matches!(job.conflict, Conflict::Newer) {
            Conflict::Newer
        } else if collisions.is_empty() {
            Conflict::Skip
        } else {
            c.checkpoint()?;
            c.phase(&target, "Waiting for a choice");
            resolve.ok_or_else(|| issue("Conflict review required"))?(&collisions)?
        };
        if matches!(resolved.conflict, Conflict::Ask) {
            return Err(issue("Stopped"));
        }
        if matches!(resolved.conflict, Conflict::Replace | Conflict::Newer)
            && collisions.iter().any(|v| v.source == v.target)
        {
            return Err(issue("A file cannot replace itself. Choose Keep both."));
        }
    }
    if matches!(resolved.conflict, Conflict::Replace | Conflict::Newer) && job.algorithm == "Off" {
        return Err(issue("Choose verification before replacing files"));
    }
    if matches!(resolved.conflict, Conflict::Replace)
        && plan
            .items
            .iter()
            .any(|item| item.approved.is_some() && item.approved_id.is_none())
    {
        return Err(issue(
            "Unable to identify a destination during review. Retry, skip or keep both.",
        ));
    }
    c.checkpoint()?;
    let job = &resolved;
    let journal = if !test && !plan.items.is_empty() {
        dir.map(|d| Journal::start(d, job, &plan.items, &target))
            .transpose()?
    } else {
        None
    };
    let items: Vec<_> = plan.items.into_iter().enumerate().collect();
    if let Some(t) = &c.timings {
        t.setup_ns
            .store(started.elapsed().as_nanos() as u64, Relaxed);
    }
    dispatch(job, c, &items, journal.as_ref(), None)?;
    if job.algorithm != "Off"
        && c.failed.load(Relaxed) == 0
        && c.skipped.load(Relaxed) == 0
        && !items.is_empty()
    {
        let base = if !test {
            Some(target)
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

fn tuned(kind: i32, verified: bool, available: usize) -> usize {
    let target = match kind {
        3 => 1,     // seek penalty
        1 | 2 => 2, // remote or removable
        4 | 5 if !verified => available,
        5 => 4,
        4 => 3,
        _ => 2,
    };
    target.min(available)
}
#[test]
fn storage_policy() {
    assert_eq!(tuned(1, true, 32), 2);
    assert_eq!(tuned(3, true, 32), 1);
    assert_eq!(tuned(5, true, 32), 4);
    assert_eq!(tuned(5, false, 128), 128);
    assert_eq!(tuned(5, true, 2), 2);
}
fn dispatch(
    job: &Job,
    c: &Control,
    items: &[(usize, Item)],
    journal: Option<&Journal>,
    manifest: Option<&[String]>,
) -> io::Result<()> {
    let available = thread::available_parallelism().map_or(1, usize::from);
    let workers = if job.workers != 0 {
        job.workers
    } else {
        let mut n = available;
        if !matches!(job.mode, Mode::Test) {
            n = tuned(
                unsafe { disk_kind(wide(&job.destination).as_ptr()) },
                job.algorithm != "Off",
                available,
            );
        }
        let mut seen = HashSet::new();
        for p in &job.sources {
            if seen.insert(p.components().next()) {
                let drive = unsafe { disk_kind(wide(p).as_ptr()) };
                n = n.min(tuned(drive, job.algorithm != "Off", available));
            }
        }
        n
    }
    .min(items.len());
    c.workers.store(workers, Relaxed);
    let next = AtomicUsize::new(0);
    let parallel = workers < available && job.workers != 1;
    thread::scope(|scope| {
        for launched in 0..workers {
            if thread::Builder::new()
                .spawn_scoped(scope, || {
                    let mut buf = Vec::new();
                    while c.checkpoint().is_ok() {
                        let Some((i, item)) = items.get(next.fetch_add(1, Relaxed)) else {
                            break;
                        };
                        let mut e = Entry {
                            source: item.src.clone(),
                            target: item.dst.clone(),
                            size: item.len,
                            status: String::new(),
                            hash: String::new(),
                            detail: String::new(),
                        };
                        let mut task = Task {
                            expected: manifest.map_or(job.expected.as_str(), |hashes| &hashes[*i]),
                            index: *i,
                            modified: item.modified,
                            source_version: item.source_version,
                            approved: item.approved,
                            approved_id: item.approved_id,
                            journal,
                            streams: vec![],
                        };
                        let result = process(job, c, &mut e, &mut buf, parallel, &mut task)
                            .and_then(|_| {
                                if task.journal.is_some() && e.status == "Verified" {
                                    let proof = Proof {
                                        hash: e.hash.clone(),
                                        streams: std::mem::take(&mut task.streams),
                                    };
                                    let record = if matches!(job.conflict, Conflict::Skip) {
                                        Event::Checked(*i, proof)
                                    } else {
                                        Event::CopyChecked(*i, e.target.clone(), proof)
                                    };
                                    task.save(record, false)
                                } else {
                                    task.save(Event::Finished(*i), false)
                                }
                            });
                        if let Err(err) = result {
                            e.status = "Failed".into();
                            e.detail = format!("{err} {}", e.detail);
                        }
                        c.record(e);
                    }
                })
                .is_err()
            {
                c.workers.store(launched, Relaxed);
                if launched == 0 {
                    return Err(issue("Windows could not start a worker"));
                }
                break;
            }
        }
        Ok::<_, io::Error>(())
    })?;
    if let Some(reason) = c.safety_error.get() {
        return Err(issue(reason.clone()));
    }
    c.checkpoint()?;
    if c.failed.load(Relaxed) == 0
        && let Some(j) = journal
    {
        j.record(Event::Closed, true)?
    }
    Ok(())
}

fn pump(
    input: &mut File,
    mut output: Option<&mut File>,
    buf: &mut [u8],
    alg: &str,
    c: &Control,
    counter: Option<&AtomicU64>,
    parallel: bool,
) -> io::Result<String> {
    if parallel
        && buf.len() >= 8 << 20
        && (alg == "BLAKE3" || alg == "Off")
        && let Some(counter) = counter
    {
        return pipeline(input, output, buf, alg, c, counter);
    }
    let mut digest = (alg != "Off").then(|| hasher(alg, parallel));
    loop {
        c.checkpoint()?;
        let n = input.read(buf)?;
        if n == 0 {
            break;
        }
        if let Some(ref mut h) = digest {
            h.update(&buf[..n])
        }
        if let Some(ref mut out) = output {
            out.write_all(&buf[..n])?
        }
        if let Some(t) = counter {
            t.fetch_add(n as u64, Relaxed);
        }
    }
    Ok(digest.map_or_else(String::new, |h| h.finish()))
}

// Keep reads in flight while the previous block is hashed and written.
// The fixed pool provides back-pressure even on slow or disconnected targets.
fn pipeline(
    src: &mut File,
    mut dst: Option<&mut File>,
    first: &mut [u8],
    alg: &str,
    c: &Control,
    count: &AtomicU64,
) -> io::Result<String> {
    use std::sync::mpsc::sync_channel;
    let mut digest = (alg != "Off").then(|| hasher(alg, true));
    // Borrow the worker's existing block. The scoped reader returns both
    // mutable slices before this call ends, including on cancellation.
    let mut spare = Vec::new();
    spare
        .try_reserve_exact(first.len())
        .map_err(|_| issue("Insufficient pipeline memory"))?;
    spare.resize(first.len(), 0u8);
    thread::scope(|scope| {
        let (recycle, pool) = sync_channel(2);
        let (send, recv) = sync_channel(1);
        recycle.send(first).unwrap();
        recycle.send(spare.as_mut_slice()).unwrap();
        let reader = thread::Builder::new().spawn_scoped(scope, move || -> io::Result<()> {
            while let Ok(block) = pool.recv() {
                c.checkpoint()?;
                let n = src.read(block)?;
                if n == 0 || send.send((block, n)).is_err() {
                    break;
                }
            }
            Ok(())
        })?;
        let result = (|| -> io::Result<()> {
            for (block, n) in recv.iter() {
                c.checkpoint()?;
                if let Some(h) = digest.as_mut() {
                    h.update(&block[..n])
                }
                if let Some(out) = dst.as_mut() {
                    out.write_all(&block[..n])?
                }
                count.fetch_add(n as u64, Relaxed);
                let _ = recycle.send(block);
            }
            Ok(())
        })();
        drop(recv);
        drop(recycle);
        let read = reader
            .join()
            .map_err(|_| issue("Read worker interrupted"))?;
        result?;
        read?;
        Ok(digest.map_or_else(String::new, |h| h.finish()))
    })
}
fn compare(a: &str, b: &str) -> io::Result<()> {
    if !a.eq_ignore_ascii_case(b) {
        return Err(issue(format!("Checksum mismatch. Expected {a}, read {b}")));
    }
    Ok(())
}
fn create(p: &Path) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(0xC0000000 | DELETE)
        .write(true)
        .share_mode(FILE_SHARE_READ)
        .create_new(true)
        .custom_flags(FILE_FLAG_SEQUENTIAL_SCAN)
        .open(p)
}
struct Task<'a> {
    expected: &'a str,
    index: usize,
    modified: u64,
    source_version: Option<SourceVersion>,
    approved: Option<(u64, u64)>,
    approved_id: Option<(u64, u32)>,
    journal: Option<&'a Journal>,
    streams: Vec<(String, String)>,
}
impl Task<'_> {
    fn state(&self) -> Option<&State> {
        self.journal?.states.get(&self.index)
    }
    fn save(&self, event: Event, durable: bool) -> io::Result<()> {
        if let Some(j) = self.journal {
            j.record(event, durable)?
        }
        Ok(())
    }
}
fn identity(file: &File) -> io::Result<(u64, u32)> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    checked_identity(info)
}
fn checked_identity(info: BY_HANDLE_FILE_INFORMATION) -> io::Result<(u64, u32)> {
    if info.nNumberOfLinks != 1 {
        return Err(issue("Expected exactly one hard link to the file"));
    }
    if info.nFileIndexHigh == 0 && info.nFileIndexLow == 0 {
        return Err(issue("Windows did not supply a file ID"));
    }
    Ok((
        ((info.nFileIndexHigh as u64) << 32) | info.nFileIndexLow as u64,
        info.dwVolumeSerialNumber,
    ))
}
#[test]
fn require_exclusive_partial() {
    let mut info = BY_HANDLE_FILE_INFORMATION {
        nNumberOfLinks: 2,
        nFileIndexLow: 1,
        ..Default::default()
    };
    assert!(checked_identity(info).is_err());
    info.nNumberOfLinks = 1;
    info.nFileIndexLow = 0;
    assert!(checked_identity(info).is_err());
    info.nFileIndexLow = 1;
    assert!(checked_identity(info).is_ok());
}
fn sibling(path: &Path, original: &Path, tag: &str) -> io::Result<()> {
    if path.parent() != original.parent()
        || path == original
        || !path.to_string_lossy().ends_with(tag)
    {
        return Err(issue("Invalid recovery file path"));
    }
    Ok(())
}
fn stage(task: &Task, e: &Entry) -> io::Result<(PathBuf, File, u64)> {
    if let Some((p, id, volume)) = task.state().and_then(|s| s.partial.as_ref()) {
        sibling(p, &e.target, "-partial")?;
        if p.try_exists()? {
            let f = OpenOptions::new()
                .access_mode(0xC0000000 | DELETE)
                .write(true)
                .share_mode(FILE_SHARE_READ)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_SEQUENTIAL_SCAN)
                .open(p)?;
            let meta = f.metadata()?;
            plain(&meta)?;
            if identity(&f)? != (*id, *volume) || meta.len() > e.size {
                return Err(issue(
                    "The partial file changed identity or grew unexpectedly",
                ));
            }
            if streams(p)?.is_empty() {
                return Ok((p.clone(), f, meta.len()));
            }
            // An interrupted named stream must not be trusted or overwritten.
        }
    }
    let p = unique(&e.target, "partial");
    let f = create(&p)?;
    if task.journal.is_some() && e.size >= 1 << 20 {
        let (id, volume) = identity(&f)?;
        task.save(Event::Partial(task.index, p.clone(), id, volume), true)?;
    }
    Ok((p, f, 0))
}

fn resume_data(
    src: &mut File,
    out: &mut File,
    buf: &mut [u8],
    length: u64,
    alg: &str,
    c: &Control,
    parallel: bool,
) -> io::Result<String> {
    let mut remaining = length;
    let mut temp = vec![0; buf.len()];
    let mut hash = hasher(alg, parallel);
    while remaining > 0 {
        c.checkpoint()?;
        let n = remaining.min(buf.len() as u64) as usize;
        src.read_exact(&mut buf[..n])?;
        out.read_exact(&mut temp[..n])?;
        if buf[..n] != temp[..n] {
            return Err(issue(
                "Saved bytes differ from source. Partial left untouched.",
            ));
        }
        hash.update(&buf[..n]);
        remaining -= n as u64;
    }
    c.reused.fetch_add(length, Relaxed);
    c.bytes.fetch_add(length, Relaxed);
    loop {
        c.checkpoint()?;
        let n = src.read(buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        out.write_all(&buf[..n])?;
        c.bytes.fetch_add(n as u64, Relaxed);
    }
    Ok(hash.finish())
}
// Keep the original handle open while checking each name after publication.
fn check_publication(path: &Path, writer: &File, size: u64) -> io::Result<()> {
    let visible = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let meta = visible.metadata()?;
    plain(&meta)?;
    if meta.len() != size || identity(&visible)? != identity(writer)? {
        return Err(issue("File identity or size changed"));
    }
    Ok(())
}
fn confirm_name(c: &Control, role: &str, path: &Path, handle: &File, size: u64) -> io::Result<()> {
    check_publication(path, handle, size).map_err(|err| {
        c.stop_for_safety(format!(
            "Cannot confirm {role} at {}. Keep all versions and inspect the file report. {err}",
            path.display()
        ))
    })
}
// Read the previous version through the same handle that will be renamed.
// A failure to read any named stream leaves the existing destination intact.
fn previous_proof(
    path: &Path,
    file: &mut File,
    alg: &str,
    c: &Control,
    buf: &mut [u8],
) -> io::Result<Proof> {
    c.phase(path, "Checking previous version");
    file.rewind()?;
    let hash = pump(file, None, buf, alg, c, None, false)?;
    let mut digests = vec![];
    let mut names = streams(path)?;
    names.sort_unstable();
    for name in names {
        let mut stream = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_SEQUENTIAL_SCAN)
            .open(stream_path(path, &name))?;
        plain(&stream.metadata()?)?;
        digests.push((name, pump(&mut stream, None, buf, alg, c, None, false)?));
    }
    Ok(Proof {
        hash,
        streams: digests,
    })
}
fn process(
    job: &Job,
    c: &Control,
    e: &mut Entry,
    buf: &mut Vec<u8>,
    parallel: bool,
    task: &mut Task,
) -> io::Result<()> {
    let moving = matches!(job.mode, Mode::Move);
    let test = matches!(job.mode, Mode::Test);
    let alg = &job.algorithm;
    if let Some(s) = task.state() {
        if s.published.is_some() {
            return Err(issue("Previously published file requires review"));
        }
        if let Some(previous) = &s.previous {
            sibling(previous, &e.target, "-previous")?;
            if previous.try_exists()? {
                if e.target.try_exists()? {
                    return Err(issue(format!(
                        "Replacement may have completed. Review {}",
                        previous.display()
                    )));
                }
                let (length, expected) = s.previous_proof.as_ref().ok_or_else(|| {
                    issue("No saved checksum for the previous version. Leave the backup in place.")
                })?;
                let mut backup = open(previous, true)?;
                let mut scratch = vec![0; 1 << 20];
                if backup.metadata()?.len() != *length
                    || previous_proof(previous, &mut backup, alg, c, &mut scratch)? != *expected
                {
                    return Err(issue(format!(
                        "Previous version changed. Inspect {}",
                        previous.display()
                    )));
                }
                c.checkpoint()?;
                rename(&backup, &e.target)?;
                confirm_name(c, "recovered version", &e.target, &backup, *length)?;
            } else if !e.target.try_exists()? {
                return Err(issue(format!(
                    "Destination and previous version are missing. Inspect {}",
                    previous.display()
                )));
            }
        }
    }
    let mut src = open(&e.source, moving)?;
    let m = src.metadata()?;
    if moving {
        // Decline linked or unidentified sources before publishing anything.
        identity(&src)?;
    }
    if m.len() != e.size || m.last_write_time() != task.modified {
        return Err(issue("Source size or modification time changed since scan"));
    }
    if !test && e.target.try_exists()? {
        let other = fs::symlink_metadata(&e.target)?;
        plain(&other)?;
        if !other.is_file() {
            return Err(issue("A folder occupies the destination"));
        }
        if matches!(job.conflict, Conflict::Skip)
            || matches!(job.conflict, Conflict::Newer) && other.modified()? >= m.modified()?
        {
            e.status = "Skipped".into();
            e.detail = "Destination already exists".into();
            return Ok(());
        }
    }
    // A path can be replaced while the conflict dialog is open, even with
    // identical size and last-write time. Check the handle we will actually use.
    if moving || task.approved.is_some() || task.source_version.is_some() {
        let scanned = task.source_version.ok_or_else(|| {
            issue("No saved source identity. Review both files and start a new transfer.")
        })?;
        if SourceVersion::read(&src)? != scanned {
            return Err(issue(
                "Source changed since scan. Review the files and start a new transfer.",
            ));
        }
    }
    // Small and medium files can hash concurrently across file workers.
    // Avoid scheduling every 1 MiB block onto a second thread pool too.
    let single_worker = c.workers.load(Relaxed) == 1;
    let parallel = parallel && (single_worker || e.size >= 32 << 20);
    let chunk = if parallel && e.size >= 32 << 20 && single_worker {
        8 << 20
    } else {
        (e.size.clamp(8192, 1 << 20) as usize).next_power_of_two()
    };
    if buf.len() < chunk {
        buf.try_reserve_exact(chunk - buf.len())
            .map_err(|_| issue("Insufficient worker memory"))?;
        buf.resize(chunk, 0)
    }
    let buf = &mut buf[..chunk];
    c.phase(&e.source, if test { "Testing" } else { "Copying" });
    if test {
        e.target = PathBuf::new();
        e.hash = pump(&mut src, None, buf, alg, c, Some(&c.bytes), parallel)?;
        if !task.expected.is_empty() {
            compare(task.expected, &e.hash)?;
            e.status = "Matched".into()
        } else {
            e.status = "Hashed".into()
        }
        return Ok(());
    }
    let (part, mut out, reused) = stage(task, e)?;
    e.detail = format!("Unpublished file retained at {}", part.display());
    e.hash = c.measure(
        |t| &t.copy_ns,
        || {
            if reused > 0 {
                c.phase(&e.source, "Checking saved bytes");
                resume_data(&mut src, &mut out, buf, reused, alg, c, parallel)
            } else {
                pump(
                    &mut src,
                    Some(&mut out),
                    buf,
                    alg,
                    c,
                    Some(&c.bytes),
                    parallel,
                )
            }
        },
    )?;
    if out.metadata()?.len() != e.size {
        return Err(issue("Length mismatch"));
    }
    // Preserve named streams (including Mark of the Web). Refuse publication
    // when the destination cannot store them.
    let names = if !moving
        && matches!(job.conflict, Conflict::Skip | Conflict::Both)
        && only_default_stream(&src, e.size)
    {
        Vec::new()
    } else {
        streams(&e.source)?
    };
    for name in names {
        let mut from = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
            .open(stream_path(&e.source, &name))?;
        let mut to = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
            .open(stream_path(&part, &name))?;
        let digest = c.measure(
            |t| &t.copy_ns,
            || pump(&mut from, Some(&mut to), buf, alg, c, None, parallel),
        )?;
        c.measure(|t| &t.flush_ns, || to.sync_all())?;
        if alg != "Off" {
            c.measure(
                |t| &t.verify_ns,
                || {
                    to.rewind()?;
                    compare(&digest, &pump(&mut to, None, buf, alg, c, None, parallel)?)
                },
            )?;
            if task.journal.is_some() {
                task.streams.push((name, digest));
            }
        }
    }
    if alg != "Off" {
        c.phase(&e.source, "Verifying");
        #[cfg(test)]
        if c.corrupt_before_readback.load(Relaxed) {
            out.rewind()?;
            out.write_all(b"!")?;
        }
        #[cfg(test)]
        if matches!(c.fault, Some(replacement_tests::Fault::DiskFull)) {
            return Err(io::Error::from_raw_os_error(112));
        }
        c.measure(|t| &t.flush_ns, || out.sync_all())?;
        c.measure(
            |t| &t.verify_ns,
            || {
                out.rewind()?;
                let actual = pump(&mut out, None, buf, alg, c, Some(&c.checked), parallel)?;
                compare(&e.hash, &actual)
            },
        )?;
    }
    out.set_times(
        FileTimes::new()
            .set_created(m.created()?)
            .set_modified(m.modified()?),
    )?;
    if m.permissions().readonly() {
        out.set_permissions(m.permissions())?
    }
    c.checkpoint()?;
    let mut backup = None;
    let replacing =
        matches!(job.conflict, Conflict::Newer | Conflict::Replace) && e.target.try_exists()?;
    if matches!(job.conflict, Conflict::Replace | Conflict::Newer)
        && task.approved.is_some()
        && !replacing
    {
        return Err(issue(
            "Reviewed destination disappeared. Inspect the folder before retrying.",
        ));
    }
    if replacing {
        let mut old = open(&e.target, true)?;
        let meta = old.metadata()?;
        if task.approved != Some((meta.len(), meta.last_write_time()))
            || task.approved_id != Some(identity(&old)?)
        {
            return Err(issue(
                "Destination changed after review. Existing file kept.",
            ));
        }
        if matches!(job.conflict, Conflict::Newer) && meta.modified()? >= m.modified()? {
            return Err(issue("Destination changed during transfer"));
        }
        let save = unique(&e.target, "previous");
        let record = if task.journal.is_some() && alg != "Off" {
            let proof = previous_proof(&e.target, &mut old, alg, c, buf)?;
            if let Some(state) = task.state()
                && state.previous.is_some()
                && !state
                    .previous_proof
                    .as_ref()
                    .is_some_and(|(len, expected)| *len == meta.len() && expected == &proof)
            {
                return Err(issue(
                    "Cannot confirm the previous version after interruption. Inspect both paths before retrying.",
                ));
            }
            Event::Backup(task.index, save.clone(), meta.len(), proof)
        } else {
            Event::Swap(task.index, save.clone())
        };
        task.save(record, true)?;
        c.checkpoint()?;
        rename(&old, &save)?;
        confirm_name(c, "previous version", &save, &old, meta.len())?;
        #[cfg(test)]
        if matches!(c.fault, Some(replacement_tests::Fault::Interrupted)) {
            return Err(issue("Simulated interruption after backup"));
        }
        backup = Some((old, save, meta.len()));
    }
    let base = e.target.clone();
    let mut number = 2;
    loop {
        let publish = |f: &File| {
            #[cfg(test)]
            if matches!(c.fault, Some(replacement_tests::Fault::Offline))
                || (matches!(c.fault, Some(replacement_tests::Fault::Disconnected))
                    && std::ptr::eq(f, &out))
            {
                return Err(io::Error::from_raw_os_error(1167));
            }
            rename(f, &e.target)
        };
        match publish(&out) {
            Ok(()) => break,
            Err(err)
                if matches!(job.conflict, Conflict::Both)
                    && matches!(err.raw_os_error(), Some(80 | 183)) =>
            {
                e.target = numbered(&base, number);
                number += 1;
            }
            Err(err) => {
                if let Some((old, save, len)) = &backup {
                    if publish(old).is_err() {
                        e.detail
                            .push_str(&format!(" Previous version at {}", save.display()))
                    } else {
                        confirm_name(c, "restored version", &e.target, old, *len)?;
                    }
                }
                return Err(err);
            }
        }
    }
    e.detail = backup.as_ref().map_or_else(String::new, |(_, p, _)| {
        format!("Previous version at {}", p.display())
    });
    e.status = if alg == "Off" { "Copied" } else { "Verified" }.into();
    if moving {
        let save = unique(&e.source, "moved");
        if task.journal.is_some() {
            // Flush the checksum, stream digests and both actual paths together
            // before touching the source. A crash cannot leave a size-only proof.
            let proof = Proof {
                hash: e.hash.clone(),
                streams: std::mem::take(&mut task.streams),
            };
            task.save(
                Event::MoveReady(task.index, e.target.clone(), save.clone(), proof),
                true,
            )?;
        }
        c.checkpoint()?;
        confirm_name(c, "move destination", &e.target, &out, e.size)?;
        if let Some((old, path, len)) = &backup {
            confirm_name(c, "previous version", path, old, *len)?;
        }
        if c.is_stopped() {
            return Err(issue("Stopped before the source rename"));
        }
        rename(&src, &save)
            .map_err(|err| issue(format!("Copy verified. Source left in place. {err}")))?;
        e.detail
            .push_str(&format!(" Original retained at {}", save.display()));
        confirm_name(c, "retained original", &save, &src, e.size)?;
        confirm_name(c, "move destination", &e.target, &out, e.size)?;
        e.status = "Moved".into();
    } else if let Some((old, path, len)) = &backup {
        confirm_name(c, "replacement", &e.target, &out, e.size)?;
        confirm_name(c, "previous version", path, old, *len)?;
    } else if alg == "Off"
        && matches!(
            job.conflict,
            Conflict::Both | Conflict::Newer | Conflict::Replace
        )
    {
        task.save(Event::Published(task.index, e.target.clone(), None), false)?;
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn corrupt_staging_does_not_replace_or_move() {
    let root = PathBuf::from("local").join(format!(
        "fault-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let dst = root.join("out");
    fs::create_dir_all(&dst).unwrap();
    let src = root.join("file");
    let old = dst.join("file");
    fs::write(&src, b"new").unwrap();
    fs::write(&old, b"old").unwrap();
    File::options()
        .write(true)
        .open(&old)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    let j = Job {
        sources: vec![src.clone()],
        destination: dst,
        mode: Mode::Move,
        conflict: Conflict::Newer,
        algorithm: "BLAKE3".into(),
        workers: 0,
        expected: String::new(),
    };
    let c = Control::default();
    c.corrupt_before_readback.store(true, Relaxed);
    run(&j, &c).unwrap();
    assert!(c.log.lock().unwrap()[0].detail.contains("mismatch"));
    assert_eq!(fs::read(&src).unwrap(), b"new");
    assert_eq!(fs::read(&old).unwrap(), b"old");
}
