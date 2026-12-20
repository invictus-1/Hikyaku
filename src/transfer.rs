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
        Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{Foundation::INVALID_HANDLE_VALUE, Storage::FileSystem::*};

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
#[derive(Default)]
pub struct Control {
    #[cfg(test)]
    corrupt_before_readback: AtomicBool,
    pub cancel: AtomicBool,
    pub pause: AtomicBool,
    pub total: AtomicU64,
    pub count: AtomicUsize,
    pub bytes: AtomicU64,
    pub checked: AtomicU64,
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
    fn checkpoint(&self) -> io::Result<()> {
        while self.pause.load(Relaxed) && !self.cancel.load(Relaxed) {
            thread::sleep(Duration::from_millis(35));
        }
        if self.cancel.load(Relaxed) {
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
struct Item {
    src: PathBuf,
    dst: PathBuf,
    len: u64,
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
                    src,
                    dst,
                    len: m.len(),
                });
            } else {
                return Err(issue("Unsupported source"));
            }
        }
        Ok(())
    }
}
pub fn run(job: &Job, c: &Control) -> io::Result<Duration> {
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
        let d = job.destination.canonicalize()?;
        plan.locks.push(guard_dir(&d)?);
        d
    };
    let mut roots = vec![];
    let below = |a: &str, b: &str| a == b || a.strip_prefix(b).is_some_and(|s| s.starts_with('\\'));
    for p in &job.sources {
        plain(&fs::symlink_metadata(p)?)?;
        let p = p.canonicalize()?;
        let Some(name) = p.file_name() else {
            return Err(issue("Select items inside a drive"));
        };
        let lower = normalized(&p);
        if !test
            && (below(&normalized(&target), &lower)
                || normalized(&target.join(name)) == lower
                    && !matches!(job.conflict, Conflict::Both))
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
    for (src, dst) in roots {
        c.phase(&src, "Scanning");
        plan.walk(src, dst)?;
    }
    if !job.expected.is_empty() && plan.items.len() != 1 {
        return Err(issue("An expected checksum requires exactly one file"));
    }
    plan.items
        .sort_unstable_by_key(|i| std::cmp::Reverse(i.len));
    let available = thread::available_parallelism().map_or(1, usize::from);
    let workers = if job.workers == 0 {
        available
    } else {
        job.workers
    }
    .min(plan.items.len());
    c.workers.store(workers, Relaxed);
    let next = AtomicUsize::new(0);
    let parallel = workers < available && job.workers != 1;
    thread::scope(|scope| {
        for _ in 0..workers {
            if thread::Builder::new()
                .spawn_scoped(scope, || {
                    let mut buf = Vec::new();
                    while c.checkpoint().is_ok() {
                        let Some(item) = plan.items.get(next.fetch_add(1, Relaxed)) else {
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
                        if let Err(err) = process(job, c, &mut e, &mut buf, parallel) {
                            e.status = "Failed".into();
                            e.detail = format!("{err} {}", e.detail);
                        }
                        c.record(e);
                    }
                })
                .is_err()
            {
                if next.load(Relaxed) == 0 {
                    return Err(issue("Windows could not start a worker"));
                }
                break;
            }
        }
        Ok::<_, io::Error>(())
    })?;
    c.checkpoint()?;
    Ok(started.elapsed())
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
fn process(
    job: &Job,
    c: &Control,
    e: &mut Entry,
    buf: &mut Vec<u8>,
    parallel: bool,
) -> io::Result<()> {
    let moving = matches!(job.mode, Mode::Move);
    let test = matches!(job.mode, Mode::Test);
    let alg = &job.algorithm;
    let mut src = open(&e.source, moving)?;
    let m = src.metadata()?;
    if m.len() != e.size {
        return Err(issue("Size changed during scan"));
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
    let chunk = if parallel && e.size >= 16 << 20 {
        8 << 20
    } else {
        1 << 20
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
        if !job.expected.is_empty() {
            compare(&job.expected, &e.hash)?;
            e.status = "Matched".into()
        } else {
            e.status = "Hashed".into()
        }
        return Ok(());
    }
    let part = unique(&e.target, "partial");
    let mut out = create(&part)?;
    e.detail = format!("Unpublished file retained at {}", part.display());
    e.hash = pump(
        &mut src,
        Some(&mut out),
        buf,
        alg,
        c,
        Some(&c.bytes),
        parallel,
    )?;
    if out.metadata()?.len() != e.size {
        return Err(issue("Length mismatch"));
    }
    // Preserve named streams (including Mark of the Web). Refuse publication
    // when the destination cannot store them.
    for name in streams(&e.source)? {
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
        let digest = pump(&mut from, Some(&mut to), buf, alg, c, None, parallel)?;
        to.sync_all()?;
        if alg != "Off" {
            to.rewind()?;
            compare(&digest, &pump(&mut to, None, buf, alg, c, None, parallel)?)?;
        }
    }
    if alg != "Off" {
        c.phase(&e.source, "Verifying");
        #[cfg(test)]
        if c.corrupt_before_readback.load(Relaxed) {
            out.rewind()?;
            out.write_all(b"!")?;
        }
        out.sync_all()?;
        out.rewind()?;
        let actual = pump(&mut out, None, buf, alg, c, Some(&c.checked), parallel)?;
        compare(&e.hash, &actual)?;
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
    if matches!(job.conflict, Conflict::Newer) && e.target.try_exists()? {
        let old = open(&e.target, true)?;
        if old.metadata()?.modified()? >= m.modified()? {
            return Err(issue("Destination changed during transfer"));
        }
        let save = unique(&e.target, "previous");
        rename(&old, &save)?;
        backup = Some((old, save));
    }
    let base = e.target.clone();
    let mut number = 2;
    loop {
        match rename(&out, &e.target) {
            Ok(()) => break,
            Err(err)
                if matches!(job.conflict, Conflict::Both)
                    && matches!(err.raw_os_error(), Some(80 | 183)) =>
            {
                e.target = numbered(&base, number);
                number += 1;
            }
            Err(err) => {
                if let Some((old, save)) = &backup
                    && rename(old, &e.target).is_err()
                {
                    e.detail
                        .push_str(&format!(" Previous version at {}", save.display()))
                }
                return Err(err);
            }
        }
    }
    e.detail = backup.map_or_else(String::new, |(_, p)| {
        format!("Previous version at {}", p.display())
    });
    e.status = if alg == "Off" { "Copied" } else { "Verified" }.into();
    if moving {
        c.checkpoint()?;
        let save = unique(&e.source, "moved");
        rename(&src, &save)
            .map_err(|err| issue(format!("Copy verified. Source left in place. {err}")))?;
        e.detail
            .push_str(&format!(" Original retained at {}", save.display()));
        e.status = "Moved".into();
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
