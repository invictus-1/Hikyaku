//! Copies files and proves the copies.
//!
//! Every file goes the same way: read, write under a temporary name, make it
//! survive a power cut, read it back from the drive, compare, and only then give
//! it its real name. Large files are split between several threads. Small ones
//! are handled in batches, so that one emptying of the drive's memory serves many.
use super::{disk::*, *};
use blake3::hazmat::{HasherExt, Mode as Tree, merge_subtrees_non_root, merge_subtrees_root};
use std::sync::{OnceLock, atomic::AtomicBool};

/// Large files are worked on in blocks of this size.
pub(super) const BLOCK: usize = 4 << 20;
/// Files up to this size fit a batch.
const SMALL: u64 = BLOCK as u64;
/// Above this a file gets as many threads as the drives are worth.
const MEDIUM: u64 = 64 << 20;
/// What one batch holds in memory.
const BATCH: usize = 16 << 20;
/// Extra streams up to this size go along with a batch.
const SMALL_STREAMS: u64 = 1 << 20;
/// How often a block that came back wrong is written again.
const RETRIES: usize = 2;

type Sum = [u8; 32];

/// How many threads a pair of drives is worth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Tune {
    /// Threads for small files.
    pub small: usize,
    /// Small files a thread handles at once.
    pub batch: usize,
    /// Middling files at the same time, with up to two threads each.
    pub medium: usize,
    /// Large files at the same time.
    pub files: usize,
    /// Threads for each of them.
    pub lanes: usize,
}
impl Tune {
    pub fn of(kind: i32) -> Self {
        let (small, batch, medium, files, lanes) = match kind {
            5 => (24, 64, 16, 3, 8), // NVMe
            4 => (12, 64, 6, 2, 6),  // other SSDs
            3 => (1, 64, 1, 1, 2),   // drives with a head that has to move
            1 => (8, 16, 4, 2, 4),   // network
            _ => (2, 32, 2, 1, 2),   // sticks, cards and what Windows can't tell
        };
        Self {
            small,
            batch,
            medium,
            files,
            lanes,
        }
    }
    pub fn with(self, other: Self) -> Self {
        Self {
            small: self.small.min(other.small),
            batch: self.batch.min(other.batch),
            medium: self.medium.min(other.medium),
            files: self.files.min(other.files),
            lanes: self.lanes.min(other.lanes),
        }
    }
    /// The number set by hand counts files at the same time.
    pub fn chosen(mut self, workers: usize) -> Self {
        let cores = thread::available_parallelism().map_or(1, usize::from);
        if workers > 0 {
            self.small = workers.min(128);
            self.medium = workers.min(32);
            self.files = workers.min(self.files);
        } else {
            self.small = self.small.min(cores.max(2));
            self.medium = self.medium.min(cores.max(2));
        }
        self
    }
}

/// Everything one transfer shares between its threads.
pub(super) struct Ctx<'a> {
    pub job: &'a Job,
    pub c: &'a Control,
    pub journal: Option<&'a Journal>,
    /// The folder everything goes into. Empty for a test.
    pub root: PathBuf,
    /// The same folder as the file system calls it.
    root_name: Vec<u16>,
    pub volume: Option<Volume>,
    pub commit: Commit,
    /// Set while an interrupted transfer goes on.
    pub resumed: bool,
    /// Where replaced files go. Made when the first one is replaced.
    pub kept: String,
    kept_ready: OnceLock<()>,
    /// Originals whose copies are proven.
    pub done: Mutex<Vec<Original>>,
    pool: Mutex<Vec<(Lane, Block)>>,
}
pub(super) struct Original {
    pub index: usize,
    pub path: PathBuf,
    pub version: Version,
    /// Not everything the original held could be kept at the destination.
    pub incomplete: bool,
}

impl<'a> Ctx<'a> {
    pub fn new(
        job: &'a Job,
        c: &'a Control,
        journal: Option<&'a Journal>,
        root: PathBuf,
        kept: String,
    ) -> io::Result<Self> {
        let test = root.as_os_str().is_empty();
        let volume = if test { None } else { Some(Volume::of(&root)?) };
        let root_name = match &volume {
            Some(v) if !v.remote() => paths::plain_name(&guard_dir(&root)?)?,
            _ => vec![],
        };
        Ok(Self {
            job,
            c,
            journal,
            commit: Commit::new(volume.as_ref().map_or(Format::Other, |v| v.format)),
            root,
            root_name,
            volume,
            resumed: false,
            kept,
            kept_ready: OnceLock::new(),
            done: Mutex::default(),
            pool: Mutex::default(),
        })
    }
    fn verify(&self) -> bool {
        self.job.algorithm != "Off"
    }
    fn moving(&self) -> bool {
        matches!(self.job.mode, Mode::Move)
    }
    pub fn target(&self, item: &Item) -> PathBuf {
        self.root.join(&item.rel)
    }
    fn take(&self) -> io::Result<(Lane, Block)> {
        if let Some(pair) = self.pool.lock().unwrap().pop() {
            return Ok(pair);
        }
        Ok((Lane::new(&self.c.gauge)?, Block::new(BLOCK)?))
    }
    fn give(&self, pair: (Lane, Block)) {
        self.pool.lock().unwrap().push(pair);
    }
    /// A new file must be in the chosen folder and nowhere else. A folder that
    /// was swapped for a link after the scan would send it somewhere else. Once
    /// the file is in there, its folder can't be swapped any more.
    fn check_place(&self, file: &File, rel: &Path) -> io::Result<()> {
        if self.root_name.is_empty() {
            return Ok(());
        }
        let actual = paths::plain_name(file)?;
        let mut expected = self.root_name.clone();
        if expected.last() != Some(&(b'\\' as u16)) {
            expected.push(b'\\' as u16);
        }
        expected.extend(rel.as_os_str().encode_wide());
        if fold(actual.into_iter()) != fold(expected.into_iter())
            || Some(Identity::of(file)?.volume) != self.volume.as_ref().map(|v| v.serial)
        {
            return Err(issue(
                "The folder was redirected to another place. Nothing was written there",
            ));
        }
        Ok(())
    }
}

/// BLAKE3 of one block as a part of a larger file.
fn part_sum(data: &[u8], offset: u64) -> Sum {
    let mut h = blake3::Hasher::new();
    h.set_input_offset(offset);
    h.update(data);
    h.finalize_non_root()
}
/// Puts the blocks' values together to the file's ordinary BLAKE3.
fn whole_sum(parts: &[Sum]) -> String {
    fn below(parts: &[Sum]) -> Sum {
        if let [one] = parts {
            return *one;
        }
        let (a, b) = parts.split_at(split(parts.len()));
        merge_subtrees_non_root(&below(a), &below(b), Tree::Hash)
    }
    // Every block but the last one holds the same power of two of bytes.
    fn split(n: usize) -> usize {
        n.next_power_of_two() / 2
    }
    let (a, b) = parts.split_at(split(parts.len()));
    merge_subtrees_root(&below(a), &below(b), Tree::Hash)
        .to_hex()
        .to_string()
}
fn digest(alg: &str, data: &[u8]) -> String {
    let mut h = hasher(alg, false);
    h.update(data);
    h.finish()
}

/// Checksums that can only be made from front to back. Threads hand in their
/// blocks in turn.
struct InOrder {
    state: Mutex<(u64, Option<crate::hash::Hash>)>,
    wake: Condvar,
}
impl InOrder {
    fn new(alg: &str) -> Self {
        Self {
            state: Mutex::new((0, Some(hasher(alg, false)))),
            wake: Condvar::new(),
        }
    }
    fn add(&self, k: u64, data: &[u8], stop: &AtomicBool) -> io::Result<()> {
        let mut s = self.state.lock().unwrap();
        while s.0 != k {
            if stop.load(Relaxed) {
                return Err(stopped());
            }
            s = self
                .wake
                .wait_timeout(s, Duration::from_millis(50))
                .unwrap()
                .0;
        }
        s.1.as_mut().expect("still in use").update(data);
        s.0 += 1;
        self.wake.notify_all();
        Ok(())
    }
    fn finish(self) -> String {
        self.state
            .into_inner()
            .unwrap()
            .1
            .expect("finished once")
            .finish()
    }
}

/// Gets a buffer, the number of the block, where it begins and how long it is.
type Work<'a> = dyn Fn(&Lane, &mut Block, usize, u64, usize) -> io::Result<()> + Sync + 'a;

/// Runs `work` for every block of a file on up to `lanes` threads. The first
/// error stops them all.
fn blocks(
    ctx: &Ctx,
    lanes: usize,
    size: u64,
    stop: &AtomicBool,
    work: &Work<'_>,
) -> io::Result<()> {
    let count = size.div_ceil(BLOCK as u64);
    let next = AtomicU64::new(0);
    let problem = Mutex::new(None);
    let run = || {
        let result = (|| {
            let mut pair = ctx.take()?;
            while !stop.load(Relaxed) {
                ctx.c.checkpoint()?;
                let k = next.fetch_add(1, Relaxed);
                if k >= count {
                    break;
                }
                let offset = k * BLOCK as u64;
                let len = (size - offset).min(BLOCK as u64) as usize;
                work(&pair.0, &mut pair.1, k as usize, offset, len)?;
            }
            ctx.give(pair);
            Ok(())
        })();
        if let Err(e) = result
            && !stop.swap(true, Relaxed)
        {
            *problem.lock().unwrap() = Some(e);
        }
    };
    let extra = (lanes as u64).min(count).saturating_sub(1);
    if extra == 0 {
        run();
    } else {
        thread::scope(|s| {
            for _ in 0..extra {
                // Fewer threads are only slower.
                if thread::Builder::new().spawn_scoped(s, run).is_err() {
                    break;
                }
            }
            run();
        });
    }
    match problem.into_inner().unwrap() {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// What a source held, block by block.
struct Proofs {
    parts: Vec<Sum>,
    hash: String,
}
/// Reads a file with several threads. With `out`, writes it there as well. With
/// `reuse`, blocks that are already right are left alone.
fn stream_file(
    ctx: &Ctx,
    lanes: usize,
    src: &Direct,
    size: u64,
    out: Option<(&Direct, bool)>,
    count: bool,
) -> io::Result<Proofs> {
    let alg = ctx.job.algorithm.as_str();
    let hashing = alg != "Off";
    if size == 0 {
        return Ok(Proofs {
            parts: vec![],
            hash: if hashing {
                digest(alg, b"")
            } else {
                String::new()
            },
        });
    }
    let n = size.div_ceil(BLOCK as u64) as usize;
    let parts = Mutex::new(vec![[0u8; 32]; n]);
    let order = (hashing && (alg != "BLAKE3" || n == 1)).then(|| InOrder::new(alg));
    let stop = AtomicBool::new(false);
    blocks(ctx, lanes, size, &stop, &|lane, buf, k, offset, len| {
        src.read(lane, buf, offset, len)?;
        if hashing {
            let sum = part_sum(&buf[..len], offset);
            parts.lock().unwrap()[k] = sum;
        }
        if let Some((out, reuse)) = out {
            let mut same = false;
            if reuse {
                let mut other = ctx.take()?;
                same = out.read(&other.0, &mut other.1, offset, len).is_ok()
                    && other.1[..len] == buf[..len];
                ctx.give(other);
            }
            if same {
                ctx.c.reused.fetch_add(len as u64, Relaxed);
            } else {
                out.write(lane, buf, offset, len)?;
            }
        }
        if let Some(o) = &order {
            o.add(k as u64, &buf[..len], &stop)?;
        }
        if count {
            ctx.c.bytes.fetch_add(len as u64, Relaxed);
        }
        Ok(())
    })?;
    let parts = parts.into_inner().unwrap();
    let hash = match order {
        Some(o) => o.finish(),
        None if hashing => whole_sum(&parts),
        None => String::new(),
    };
    Ok(Proofs { parts, hash })
}
/// Reads a copy from the drive. Gives the blocks that differ.
fn read_back(
    ctx: &Ctx,
    lanes: usize,
    out: &Direct,
    size: u64,
    parts: &[Sum],
    count: bool,
) -> io::Result<Vec<usize>> {
    let bad = Mutex::new(vec![]);
    blocks(
        ctx,
        lanes,
        size,
        &AtomicBool::new(false),
        &|lane, buf, k, offset, len| {
            out.read(lane, buf, offset, len)?;
            if part_sum(&buf[..len], offset) != parts[k] {
                bad.lock().unwrap().push(k);
            }
            if count {
                ctx.c.checked.fetch_add(len as u64, Relaxed);
            }
            Ok(())
        },
    )?;
    let mut bad = bad.into_inner().unwrap();
    bad.sort_unstable();
    Ok(bad)
}
/// Writes the blocks that came back wrong again. An error means the copy can't
/// be trusted.
fn repair(
    ctx: &Ctx,
    src: &Direct,
    out: &Direct,
    size: u64,
    proofs: &Proofs,
    mut bad: Vec<usize>,
    note: &mut String,
) -> io::Result<()> {
    if bad.is_empty() {
        return Ok(());
    }
    let first = bad.len();
    for _ in 0..RETRIES {
        let mut pair = ctx.take()?;
        for &k in &bad {
            ctx.c.checkpoint()?;
            let offset = k as u64 * BLOCK as u64;
            let len = (size - offset).min(BLOCK as u64) as usize;
            src.read(&pair.0, &mut pair.1, offset, len)?;
            if part_sum(&pair.1[..len], offset) != proofs.parts[k] {
                return Err(issue(
                    "The original reads differently each time. Its drive or this PC's memory may be failing. Nothing was kept",
                ));
            }
            out.write(&pair.0, &mut pair.1, offset, len)?;
        }
        out.0.set_len(size)?;
        ctx.commit.write_out(&out.0)?;
        ctx.commit.settle(&out.0)?;
        #[cfg(test)]
        ctx.c.tamper(out, false)?;
        let mut still = vec![];
        for &k in &bad {
            let offset = k as u64 * BLOCK as u64;
            let len = (size - offset).min(BLOCK as u64) as usize;
            out.read(&pair.0, &mut pair.1, offset, len)?;
            if part_sum(&pair.1[..len], offset) != proofs.parts[k] {
                still.push(k);
            }
        }
        ctx.give(pair);
        bad = still;
        if bad.is_empty() {
            also(
                note,
                &count(
                    "{n} parts came back wrong from the drive and were written again. Consider checking that drive.",
                    first,
                ),
            );
            return Ok(());
        }
    }
    Err(issue(
        "The drive gives back something else than was written to it. The copy was removed. The drive, its cable or its port may be failing",
    ))
}

/// A source that is open and may be copied.
struct Opened {
    src: Direct,
    basic: Basic,
    version: Version,
    streams: Vec<(String, u64)>,
}
enum Start {
    Copy(Opened),
    /// Nothing left to do for this file.
    Ready(Outcome),
}
/// How a file ended.
#[derive(Default)]
pub(super) struct Outcome {
    pub status: &'static str,
    pub target: PathBuf,
    pub hash: String,
    pub streams: Vec<(String, String)>,
    pub detail: String,
    size: u64,
    original: Option<Original>,
}

fn open_existing(path: &Path) -> io::Result<Option<File>> {
    match OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
    {
        Ok(f) => Ok(Some(f)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
impl Ctx<'_> {
    /// Whether the source is really newer. FAT keeps times to two seconds.
    fn newer(&self, source: &Basic, target: i64) -> bool {
        let slack = match self.volume.as_ref().map(|v| v.format) {
            Some(Format::Ntfs) => 0,
            _ => 20_000_000,
        };
        source.modified > target.saturating_add(slack)
    }
    fn start(&self, index: usize, item: &Item) -> io::Result<Start> {
        let src = self
            .c
            .gauge
            .ask(|| Direct::source(&item.src, self.job.leaves()));
        let src = match src {
            Err(e) if self.resumed && self.job.leaves() && e.kind() == io::ErrorKind::NotFound => {
                return self.moved_before(item)?.map(Start::Ready).ok_or(e);
            }
            src => src?,
        };
        let m = src.0.metadata()?;
        let size = m.len();
        // The scan may be older than the file.
        if size != item.len {
            self.c.total.fetch_add(size, Relaxed);
            self.c.total.fetch_sub(item.len, Relaxed);
        }
        let opened = Opened {
            version: Version::of(&src.0)?,
            basic: Basic::of(&m),
            streams: streams_of(&src.0)?,
            src,
        };
        let target = self.target(item);
        let volume = self.volume.as_ref().expect("copies have a destination");
        if size > u32::MAX as u64 && volume.format == Format::Fat {
            return Err(issue(
                "This drive is formatted as FAT32, which can't hold files over 4 GB. exFAT or NTFS can",
            ));
        }
        if self.job.leaves() && opened.version.id.links > 1 {
            return Err(issue(
                "This file has a second name elsewhere on its drive (a hard link). Copy it instead",
            ));
        }
        if let Some(existing) = open_existing(&target)? {
            let m = existing.metadata()?;
            if m.is_dir() {
                return Err(issue("A folder with this name is already there"));
            }
            if self.resumed
                && let Some(found) = self.already_there(index, item, &opened, &target)?
            {
                return Ok(Start::Ready(found));
            }
            let skip = match self.job.conflict {
                Conflict::Skip | Conflict::Ask => Some(tr("A file with this name is already there")),
                Conflict::Newer if !self.newer(&opened.basic, m.last_write_time() as i64) => {
                    Some(tr("The file that is there is as new or newer"))
                }
                _ => None,
            };
            if let Some(why) = skip {
                self.c.total.fetch_sub(size, Relaxed);
                return Ok(Start::Ready(Outcome {
                    status: "Skipped",
                    target,
                    detail: why.into(),
                    size,
                    ..Default::default()
                }));
            }
        }
        // On one drive a move only changes the name. No byte is written, so none
        // can get lost.
        if self.job.leaves() && opened.version.id.volume == volume.serial {
            let mut detail = String::new();
            match self.publish(item, &opened.src.0, &opened.basic, &mut detail) {
                Ok(target) => {
                    #[cfg(test)]
                    self.c.trip(Fault::Unrecorded)?;
                    self.c.bytes.fetch_add(size, Relaxed);
                    self.c.checked.fetch_add(size, Relaxed);
                    return Ok(Start::Ready(Outcome {
                        status: "Moved",
                        target,
                        detail: sentences(&[
                            tr("Moved in place, nothing had to be copied."),
                            &detail,
                        ]),
                        size,
                        ..Default::default()
                    }));
                }
                // Two drives with the same number.
                Err(e) if e.raw_os_error() == Some(17) => (),
                Err(e) => return Err(e),
            }
        }
        Ok(Start::Copy(opened))
    }
    /// A move on one drive only renames, and the interruption can come before that is
    /// written down. Then the original is gone, and the file with its size and its
    /// time of change is already at its new place.
    fn moved_before(&self, item: &Item) -> io::Result<Option<Outcome>> {
        let base = self.target(item);
        let mut target = base.clone();
        let mut n = 2;
        while let Some(there) = open_existing(&target)? {
            let m = there.metadata()?;
            let same = m.len() == item.len && item.modified == Some(m.last_write_time() as i64);
            if m.is_file() && same {
                let mut detail = tr("Moved in place, nothing had to be copied.").to_owned();
                let kept = self.root.join(&self.kept).join(&item.rel);
                let replaces = matches!(self.job.conflict, Conflict::Newer | Conflict::Replace);
                if replaces && fs::symlink_metadata(&kept).is_ok() {
                    also(
                        &mut detail,
                        &fill("The earlier file is at {path}", &[("path", &shown(&kept))]),
                    );
                }
                self.c.bytes.fetch_add(item.len, Relaxed);
                self.c.checked.fetch_add(item.len, Relaxed);
                self.c.reused.fetch_add(item.len, Relaxed);
                return Ok(Some(Outcome {
                    status: "Moved",
                    target,
                    detail,
                    size: item.len,
                    ..Default::default()
                }));
            }
            if !matches!(self.job.conflict, Conflict::Both) {
                break;
            }
            target = numbered(&base, n);
            n += 1;
        }
        Ok(None)
    }
    /// After an interruption a finished file can lack its record. Its content
    /// tells.
    fn already_there(
        &self,
        index: usize,
        item: &Item,
        opened: &Opened,
        target: &Path,
    ) -> io::Result<Option<Outcome>> {
        let mut candidate = target.to_owned();
        let mut n = 2;
        loop {
            let Ok(file) = Direct::source(&candidate, false) else {
                return Ok(None);
            };
            if file.0.metadata()?.len() == opened.version.size {
                self.c
                    .phase(&candidate, tr("Checking what is already there"));
                let size = opened.version.size;
                let source = stream_file(self, 2, &opened.src, size, None, false)?;
                let there = stream_file(self, 2, &file, size, None, false)?;
                let same = if self.verify() {
                    source.parts == there.parts && source.hash == there.hash
                } else {
                    false
                };
                if same {
                    self.c.bytes.fetch_add(size, Relaxed);
                    self.c.checked.fetch_add(size, Relaxed);
                    self.c.reused.fetch_add(size, Relaxed);
                    return Ok(Some(Outcome {
                        status: "Verified",
                        target: candidate,
                        hash: source.hash,
                        detail: tr("Was already copied before the interruption.").into(),
                        size,
                        original: self.moving().then(|| Original {
                            index,
                            path: item.src.clone(),
                            version: opened.version,
                            // Its streams weren't compared.
                            incomplete: !opened.streams.is_empty(),
                        }),
                        ..Default::default()
                    }));
                }
            }
            if !matches!(self.job.conflict, Conflict::Both) {
                return Ok(None);
            }
            candidate = numbered(target, n);
            n += 1;
        }
    }
    /// Gives a finished file its name. Never replaces anything: a file that has
    /// to make room keeps its own name in a folder for replaced files.
    fn publish(
        &self,
        item: &Item,
        file: &File,
        basic: &Basic,
        detail: &mut String,
    ) -> io::Result<PathBuf> {
        let base = self.target(item);
        #[cfg(test)]
        self.c.trip(Fault::Publish)?;
        let mut target = base.clone();
        let mut n = 2;
        loop {
            match rename(file, &target) {
                Ok(()) => return Ok(target),
                Err(e) if !matches!(e.raw_os_error(), Some(80 | 183)) => return Err(e),
                Err(_) => (),
            }
            match self.job.conflict {
                Conflict::Both => {
                    target = numbered(&base, n);
                    n += 1;
                }
                Conflict::Newer | Conflict::Replace => {
                    let kept = self.set_aside(item, &target, basic)?;
                    #[cfg(test)]
                    self.c.trip(Fault::BetweenRenames)?;
                    let placed = rename(file, &target);
                    if let Err(e) = placed {
                        // Put the old one back where it was.
                        let undone = open(&kept, true).and_then(|old| rename(&old, &target));
                        if undone.is_err() {
                            return Err(told(fill(
                                "{why}. The file that was there is now at {path}",
                                &[("why", &explain(&e)), ("path", &shown(&kept))],
                            )));
                        }
                        return Err(e);
                    }
                    also(
                        detail,
                        &fill("The earlier file is at {path}", &[("path", &shown(&kept))]),
                    );
                    return Ok(target);
                }
                _ => {
                    return Err(issue(
                        "A file with this name appeared during the copy. It was left as it is",
                    ));
                }
            }
        }
    }
    fn set_aside(&self, item: &Item, target: &Path, basic: &Basic) -> io::Result<PathBuf> {
        let old = open(target, true)?;
        let now = Version::of(&old)?;
        match self.job.conflict {
            Conflict::Replace => {
                // Only what was shown in the question may be replaced.
                let agreed = item.approved.ok_or_else(|| {
                    issue("A file with this name appeared after the question. It was left as it is")
                })?;
                if !agreed.id.same_file(&now.id)
                    || (agreed.size, agreed.modified) != (now.size, now.modified)
                {
                    return Err(issue(
                        "The file that is there changed after the question. It was left as it is",
                    ));
                }
            }
            _ => {
                if !self.newer(basic, now.modified) {
                    return Err(issue(
                        "The file that is there changed during the copy. It was left as it is",
                    ));
                }
            }
        }
        let folder = self.root.join(&self.kept);
        if self.kept_ready.get().is_none() {
            match fs::create_dir(&folder) {
                Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
                _ => _ = self.kept_ready.set(()),
            }
        }
        let place = folder.join(&item.rel);
        if let Some(parent) = place.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut free = place.clone();
        let mut n = 2;
        loop {
            match rename(&old, &free) {
                Ok(()) => return Ok(free),
                Err(e) if matches!(e.raw_os_error(), Some(80 | 183)) => {
                    free = numbered(&place, n);
                    n += 1;
                }
                Err(e) => return Err(e),
            }
        }
    }
    /// Extra data streams, if the destination can hold them.
    fn streams_to_keep<'s>(
        &self,
        opened: &'s Opened,
        lost: &mut bool,
        detail: &mut String,
    ) -> &'s [(String, u64)] {
        if opened.streams.is_empty() || self.volume.as_ref().is_some_and(|v| v.streams) {
            return &opened.streams;
        }
        // The mark of a download is the one that is no loss.
        let names = opened
            .streams
            .iter()
            .map(|(n, _)| n.trim_start_matches(':').trim_end_matches(":$DATA"))
            .filter(|n| *n != "Zone.Identifier")
            .collect::<Vec<_>>();
        if !names.is_empty() {
            *lost = true;
            also(
                detail,
                &fill(
                    "This drive can't hold extra data that belonged to the file: {names}.",
                    &[("names", &names.join(", "))],
                ),
            );
        }
        &[]
    }
}

/// Removes an unfinished copy, unless it can be continued later.
fn discard(ctx: &Ctx, out: &Direct, recorded: bool) {
    if !(recorded && ctx.c.is_stopped()) {
        let _ = remove(&out.0);
    }
}

fn copy_large(ctx: &Ctx, lanes: usize, index: usize, item: &Item) -> io::Result<Outcome> {
    let c = ctx.c;
    let opened = match ctx.start(index, item)? {
        Start::Ready(done) => return Ok(done),
        Start::Copy(o) => o,
    };
    let size = opened.version.size;
    let target = ctx.target(item);
    c.phase(&item.src, tr("Copying"));
    // Continue an unfinished copy if it is still the same file.
    let earlier = ctx
        .journal
        .and_then(|j| j.states.get(&index))
        .and_then(|s| s.partial.as_ref())
        .and_then(|(path, id)| {
            let file = Direct::reopen(path).ok()?;
            (path.parent() == target.parent() && Identity::of(&file.0).ok()? == *id)
                .then(|| (path.clone(), file))
        });
    let mut recorded = false;
    let named = std::cell::Cell::new(false);
    let (part, out, reuse) = match earlier {
        Some((path, file)) => {
            recorded = true;
            (path, file, true)
        }
        None => {
            let path = ctx.part(&target);
            (path.clone(), Direct::create(&path, false)?, false)
        }
    };
    let result = (|| {
        ctx.check_place(
            &out.0,
            &item
                .rel
                .with_file_name(part.file_name().expect("always has a name")),
        )?;
        if let Some(j) = ctx.journal
            && !recorded
            && size >= 16 << 20
        {
            let id = Identity::of(&out.0)?;
            if id.file.is_some() {
                j.record(&Line::Partial(index, part.clone(), id), true)?;
                recorded = true;
            }
        }
        // Reserve the room at once. A full drive shows here, and threads can
        // write anywhere in the file.
        out.0.set_len(round_up(size))?;
        let proofs = c.measure(
            |t| &t.copy_ns,
            || stream_file(ctx, lanes, &opened.src, size, Some((&out, reuse)), true),
        )?;
        out.0.set_len(size)?;
        let mut detail = String::new();
        let mut lost = false;
        let mut streams = vec![];
        for (name, len) in ctx.streams_to_keep(&opened, &mut lost, &mut detail) {
            let from = Direct::stream(&stream_path(&item.src, name))?;
            let path = stream_path(&part, name);
            let to = match Direct::create(&path, true) {
                // Left over from the interruption. Its content is written anew.
                Err(e) if reuse && e.kind() == io::ErrorKind::AlreadyExists => Direct(
                    OpenOptions::new()
                        .read(true)
                        .write(true)
                        .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
                        .custom_flags(FILE_FLAG_OVERLAPPED | FILE_FLAG_NO_BUFFERING)
                        .open(&path)?,
                ),
                other => other?,
            };
            to.0.set_len(round_up(*len))?;
            let sums = stream_file(ctx, 1, &from, *len, Some((&to, false)), false)?;
            to.0.set_len(*len)?;
            ctx.commit.write_out(&to.0)?;
            ctx.commit.settle(&to.0)?;
            if ctx.verify() {
                let bad = read_back(ctx, 1, &to, *len, &sums.parts, false)?;
                repair(ctx, &from, &to, *len, &sums, bad, &mut detail)?;
                streams.push((name.clone(), sums.hash));
            }
        }
        opened.basic.apply(&out.0)?;
        c.measure(
            |t| &t.flush_ns,
            || {
                c.gauge.watch(|| {
                    ctx.commit.write_out(&out.0)?;
                    ctx.commit.settle(&out.0)
                })
            },
        )?;
        #[cfg(test)]
        c.tamper(&out, true)?;
        if ctx.verify() {
            c.phase(&item.src, tr("Checking the copy"));
            c.measure(
                |t| &t.verify_ns,
                || {
                    let bad = read_back(ctx, lanes, &out, size, &proofs.parts, true)?;
                    let repaired = !bad.is_empty();
                    repair(ctx, &opened.src, &out, size, &proofs, bad, &mut detail)?;
                    if repaired {
                        opened.basic.apply(&out.0)?;
                    }
                    Ok::<_, io::Error>(())
                },
            )?;
        }
        c.checkpoint()?;
        let target = ctx.publish(item, &out.0, &opened.basic, &mut detail)?;
        named.set(true);
        // The new name has to survive a power cut as well.
        ctx.commit.write_out(&out.0)?;
        ctx.commit.settle(&out.0)?;
        Ok(ctx.finished(
            index,
            item,
            &opened,
            target,
            proofs.hash,
            streams,
            detail,
            lost,
        ))
    })();
    if result.is_err() && !named.get() {
        discard(ctx, &out, recorded);
    }
    result
}
impl Ctx<'_> {
    /// The name of a copy until it is proven.
    fn part(&self, target: &Path) -> PathBuf {
        unique(target, self.journal.map_or("partial", |j| &j.mark))
    }
    #[allow(clippy::too_many_arguments)]
    fn finished(
        &self,
        index: usize,
        item: &Item,
        opened: &Opened,
        target: PathBuf,
        hash: String,
        streams: Vec<(String, String)>,
        detail: String,
        lost: bool,
    ) -> Outcome {
        Outcome {
            status: if self.verify() { "Verified" } else { "Copied" },
            target,
            hash,
            streams,
            detail: detail.trim().to_owned(),
            size: opened.version.size,
            original: self.moving().then(|| Original {
                index,
                path: item.src.clone(),
                version: opened.version,
                incomplete: lost,
            }),
        }
    }
}

/// A small file between two steps of its batch.
struct Staged<'i> {
    index: usize,
    item: &'i Item,
    opened: Opened,
    out: Direct,
    part: PathBuf,
    /// Where its bytes are in the batch's memory.
    at: usize,
    hash: String,
    streams: Vec<(String, Vec<u8>)>,
    detail: String,
    lost: bool,
}
/// Memory of one thread that copies small files.
struct Desk {
    lane: Lane,
    batch: Block,
    page: Block,
}

fn stage<'i>(
    ctx: &Ctx,
    desk: &mut Desk,
    at: usize,
    index: usize,
    item: &'i Item,
) -> io::Result<Result<Staged<'i>, Outcome>> {
    let c = ctx.c;
    let opened = match ctx.start(index, item)? {
        Start::Ready(done) => return Ok(Err(done)),
        Start::Copy(o) => o,
    };
    let size = opened.version.size;
    let mut detail = String::new();
    let mut lost = false;
    let extra = ctx.streams_to_keep(&opened, &mut lost, &mut detail);
    if at + round_up(size) as usize > desk.batch.len()
        || size > SMALL
        || extra.iter().map(|s| s.1).sum::<u64>() > SMALL_STREAMS
    {
        // It grew since the scan, or carries a lot of extra data.
        drop(opened);
        c.total.fetch_add(item.len, Relaxed);
        c.total.fetch_sub(size, Relaxed);
        return copy_large(ctx, 1, index, item).map(Err);
    }
    let target = ctx.target(item);
    let part = ctx.part(&target);
    let len = size as usize;
    if len > 0 {
        opened.src.read(&desk.lane, &mut desk.batch[at..], 0, len)?;
    }
    let hash = if ctx.verify() {
        digest(&ctx.job.algorithm, &desk.batch[at..at + len])
    } else {
        String::new()
    };
    let out = Direct::create(&part, false)?;
    let mut streams = vec![];
    let made = (|| {
        ctx.check_place(
            &out.0,
            &item
                .rel
                .with_file_name(part.file_name().expect("always has a name")),
        )?;
        if len > 0 {
            out.write(&desk.lane, &mut desk.batch[at..], 0, len)?;
            if !len.is_multiple_of(UNIT) {
                out.0.set_len(size)?;
            }
        }
        for (name, bytes) in extra {
            let n = *bytes as usize;
            let from = Direct::stream(&stream_path(&item.src, name))?;
            let to = Direct::create(&stream_path(&part, name), true)?;
            if n > 0 {
                from.read(&desk.lane, &mut desk.page, 0, n)?;
                streams.push((name.clone(), desk.page[..n].to_vec()));
                to.write(&desk.lane, &mut desk.page, 0, n)?;
                to.0.set_len(*bytes)?;
            } else {
                streams.push((name.clone(), vec![]));
            }
            ctx.commit.write_out(&to.0)?;
        }
        opened.basic.apply(&out.0)?;
        ctx.commit.write_out(&out.0)?;
        #[cfg(test)]
        c.tamper(&out, true)?;
        c.bytes.fetch_add(size, Relaxed);
        Ok(())
    })();
    if let Err(e) = made {
        let _ = remove(&out.0);
        return Err(e);
    }
    Ok(Ok(Staged {
        index,
        item,
        opened,
        out,
        part,
        at,
        hash,
        streams,
        detail,
        lost,
    }))
}
/// Compares a small copy on the drive with what was read from the source.
fn check_small(ctx: &Ctx, desk: &mut Desk, s: &mut Staged) -> io::Result<()> {
    let len = s.opened.version.size as usize;
    for (name, data) in &s.streams {
        let there = Direct::stream(&stream_path(&s.part, name))?;
        if there.0.metadata()?.len() != data.len() as u64 {
            return Err(issue("Extra data of the file wasn't kept"));
        }
        if !data.is_empty() {
            there.read(&desk.lane, &mut desk.page, 0, data.len())?;
            if desk.page[..data.len()] != data[..] {
                return Err(issue("Extra data of the file came back wrong"));
            }
        }
    }
    if s.out.0.metadata()?.len() != len as u64 {
        return Err(issue("The copy has the wrong length"));
    }
    let mut tries = 0;
    if len == 0 {
        return Ok(());
    }
    loop {
        s.out.read(&desk.lane, &mut desk.page, 0, len)?;
        if desk.page[..len] == desk.batch[s.at..s.at + len] {
            break;
        }
        if tries == RETRIES {
            return Err(issue(
                "The drive gives back something else than was written to it. The copy was removed. The drive, its cable or its port may be failing",
            ));
        }
        tries += 1;
        s.opened.src.read(&desk.lane, &mut desk.page, 0, len)?;
        if desk.page[..len] != desk.batch[s.at..s.at + len] {
            return Err(issue(
                "The original reads differently each time. Its drive or this PC's memory may be failing. Nothing was kept",
            ));
        }
        s.out.write(&desk.lane, &mut desk.batch[s.at..], 0, len)?;
        s.out.0.set_len(len as u64)?;
        s.opened.basic.apply(&s.out.0)?;
        s.out.0.sync_all()?;
        #[cfg(test)]
        ctx.c.tamper(&s.out, false)?;
    }
    if tries > 0 {
        also(
            &mut s.detail,
            tr("It came back wrong from the drive and was written again. Consider checking that drive."),
        );
    }
    ctx.c.checked.fetch_add(len as u64, Relaxed);
    Ok(())
}
/// Copies a batch of small files. Reports each through `tell`.
fn copy_batch(
    ctx: &Ctx,
    desk: &mut Desk,
    batch: &[&(usize, Item)],
    tell: &dyn Fn(usize, &Item, io::Result<Outcome>),
) {
    let c = ctx.c;
    let mut staged: Vec<Staged> = vec![];
    let mut at = 0;
    if let Some((_, item)) = batch.first() {
        c.phase(&item.src, tr("Copying"));
    }
    c.measure(
        |t| &t.copy_ns,
        || {
            for (index, item) in batch {
                let result = c
                    .checkpoint()
                    .and_then(|_| stage(ctx, desk, at, *index, item));
                match result {
                    Ok(Ok(s)) => {
                        at += round_up(s.opened.version.size) as usize;
                        staged.push(s);
                    }
                    Ok(Err(done)) => tell(*index, item, Ok(done)),
                    Err(e) => tell(*index, item, Err(e)),
                }
            }
        },
    );
    let drop_all = |staged: Vec<Staged>, e: &io::Error| {
        for s in staged {
            let _ = remove(&s.out.0);
            tell(s.index, s.item, Err(again(e)));
        }
    };
    let Some(last) = staged.last() else { return };
    if let Err(e) = c.measure(
        |t| &t.flush_ns,
        || c.gauge.watch(|| ctx.commit.settle(&last.out.0)),
    ) {
        return drop_all(staged, &e);
    }
    if ctx.verify() {
        staged = c.measure(
            |t| &t.verify_ns,
            || {
                staged
                    .into_iter()
                    .filter_map(|mut s| {
                        let result = c.checkpoint().and_then(|_| check_small(ctx, desk, &mut s));
                        match result {
                            Ok(()) => Some(s),
                            Err(e) => {
                                let _ = remove(&s.out.0);
                                tell(s.index, s.item, Err(e));
                                None
                            }
                        }
                    })
                    .collect()
            },
        );
    }
    let mut named = vec![];
    for mut s in staged {
        let result = c.checkpoint().and_then(|_| {
            let target = ctx.publish(s.item, &s.out.0, &s.opened.basic, &mut s.detail)?;
            Ok(target)
        });
        match result {
            Ok(target) => match ctx.commit.write_out(&s.out.0) {
                Ok(()) => named.push((s, target)),
                Err(e) => tell(s.index, s.item, Err(e)),
            },
            Err(e) => {
                let _ = remove(&s.out.0);
                tell(s.index, s.item, Err(e));
            }
        }
    }
    let Some((last, _)) = named.last() else {
        return;
    };
    let settled = c.gauge.watch(|| ctx.commit.settle(&last.out.0));
    for (s, target) in named {
        let result = match &settled {
            Ok(()) => {
                let streams = s
                    .streams
                    .iter()
                    .map(|(n, data)| {
                        let sum = if ctx.verify() {
                            digest(&ctx.job.algorithm, data)
                        } else {
                            String::new()
                        };
                        (n.clone(), sum)
                    })
                    .collect();
                Ok(ctx.finished(
                    s.index, s.item, &s.opened, target, s.hash, streams, s.detail, s.lost,
                ))
            }
            Err(e) => Err(again(e)),
        };
        tell(s.index, s.item, result);
    }
}
fn again(e: &io::Error) -> io::Error {
    match e.raw_os_error() {
        Some(code) => io::Error::from_raw_os_error(code),
        None => told(e.to_string()),
    }
}

/// Reads one file and gives its checksum.
fn test_file(ctx: &Ctx, lanes: usize, item: &Item) -> io::Result<Outcome> {
    ctx.c.phase(&item.src, tr("Reading"));
    let src = ctx.c.gauge.ask(|| Direct::source(&item.src, false))?;
    let size = src.0.metadata()?.len();
    if let Some(proof) = &item.proof {
        if size != item.len {
            return Err(told(fill(
                "The size changed since the transfer, from {before} to {now} bytes",
                &[("before", &item.len), ("now", &size)],
            )));
        }
        let now = streams_of(&src.0)?;
        for (name, sum) in &proof.streams {
            let Some((_, len)) = now.iter().find(|(n, _)| n == name) else {
                return Err(issue("Extra data that belonged to the file is gone"));
            };
            let stream = Direct::stream(&stream_path(&item.src, name))?;
            compare(sum, &stream_file(ctx, 1, &stream, *len, None, false)?.hash)?;
        }
    } else if size != item.len {
        ctx.c.total.fetch_add(size, Relaxed);
        ctx.c.total.fetch_sub(item.len, Relaxed);
    }
    let hash = stream_file(ctx, lanes, &src, size, None, true)?.hash;
    let expected = item
        .proof
        .as_ref()
        .map_or(ctx.job.expected.as_str(), |p| p.hash.as_str());
    let status = if expected.is_empty() {
        "Hashed"
    } else {
        compare(expected, &hash)?;
        "Matched"
    };
    Ok(Outcome {
        status,
        hash,
        size,
        ..Default::default()
    })
}

/// Works through all files.
pub(super) fn dispatch(ctx: &Ctx, items: &[(usize, Item)]) -> io::Result<()> {
    let c = ctx.c;
    let test = ctx.root.as_os_str().is_empty();
    let mut tune = ctx
        .volume
        .as_ref()
        .map_or(Tune::of(5), |v| Tune::of(v.kind));
    let mut seen = HashSet::new();
    for (_, item) in items {
        // One question per drive is enough.
        if let Some(drive) = item.src.components().next()
            && seen.insert(drive.as_os_str().to_owned())
        {
            // SAFETY: a zero-terminated path.
            tune = tune.with(Tune::of(unsafe { disk_kind(wide(&item.src).as_ptr()) }));
        }
    }
    let tune = tune.chosen(ctx.job.workers);
    let (mut large, small): (Vec<_>, Vec<_>) = items.iter().partition(|(_, i)| i.len > SMALL);
    large.sort_by_key(|(_, i)| std::cmp::Reverse(i.len));
    let tell = |index: usize, item: &Item, result: io::Result<Outcome>| {
        ctx.tell(index, item, result);
    };
    let threads = |n: usize, work: &(dyn Fn() -> io::Result<()> + Sync)| -> io::Result<()> {
        c.workers.store(n, Relaxed);
        thread::scope(|s| {
            let mut started = 0;
            for _ in 0..n {
                match thread::Builder::new().spawn_scoped(s, || {
                    if let Err(e) = work() {
                        c.stop_for_safety(explain(&e));
                    }
                }) {
                    Ok(_) => started += 1,
                    Err(e) if started == 0 => return Err(e),
                    Err(_) => break,
                }
            }
            Ok(())
        })
    };
    let medium = large.split_off(large.partition_point(|(_, i)| i.len > MEDIUM));
    for (list, files, lanes) in [
        (&large, tune.files, tune.lanes),
        (&medium, tune.medium, tune.lanes.min(2)),
    ] {
        if list.is_empty() {
            continue;
        }
        let next = AtomicUsize::new(0);
        threads(files.min(list.len()), &|| {
            while !c.is_stopped() {
                let Some((index, item)) = list.get(next.fetch_add(1, Relaxed)) else {
                    break;
                };
                let result = c.checkpoint().and_then(|_| {
                    if test {
                        test_file(ctx, lanes, item)
                    } else {
                        copy_large(ctx, lanes, *index, item)
                    }
                });
                tell(*index, item, result);
            }
            Ok(())
        })?;
        c.checkpoint_final()?;
    }
    if !small.is_empty() {
        let batch = if small.len() < tune.small * tune.batch {
            // Few files: give every thread some of them.
            small.len().div_ceil(tune.small).max(4)
        } else {
            tune.batch
        };
        let place = Mutex::new(0usize);
        threads(tune.small.min(small.len().div_ceil(batch)), &|| {
            if test {
                while !c.is_stopped() {
                    let i = {
                        let mut at = place.lock().unwrap();
                        *at += 1;
                        *at - 1
                    };
                    let Some((index, item)) = small.get(i) else {
                        break;
                    };
                    let result = c.checkpoint().and_then(|_| test_file(ctx, 1, item));
                    tell(*index, item, result);
                }
                return Ok(());
            }
            let mut desk = Desk {
                lane: Lane::new(&c.gauge)?,
                batch: Block::new(BATCH)?,
                page: Block::new(BLOCK)?,
            };
            while !c.is_stopped() {
                let mine = {
                    let mut from = place.lock().unwrap();
                    let start = *from;
                    let mut bytes = 0;
                    while *from < small.len()
                        && *from - start < batch
                        && bytes + round_up(small[*from].1.len) as usize <= BATCH
                    {
                        bytes += round_up(small[*from].1.len) as usize;
                        *from += 1;
                    }
                    &small[start..*from]
                };
                if mine.is_empty() {
                    break;
                }
                copy_batch(ctx, &mut desk, mine, &tell);
            }
            Ok(())
        })?;
    }
    c.checkpoint_final()
}

impl Ctx<'_> {
    /// Writes down how a file ended.
    fn tell(&self, index: usize, item: &Item, result: io::Result<Outcome>) {
        let c = self.c;
        let test = self.root.as_os_str().is_empty();
        let mut entry = Entry {
            source: item.src.clone(),
            target: if test {
                PathBuf::new()
            } else {
                self.target(item)
            },
            size: item.len,
            status: "Failed".into(),
            hash: String::new(),
            detail: String::new(),
        };
        match result {
            Ok(done) => {
                if let Some(j) = self.journal {
                    let line = Line::Done(
                        index,
                        Done {
                            status: done.status.into(),
                            target: done
                                .target
                                .strip_prefix(&self.root)
                                .unwrap_or(&done.target)
                                .to_owned(),
                            size: done.size,
                            proof: Proof {
                                hash: done.hash.clone(),
                                streams: done.streams,
                            },
                        },
                    );
                    if let Err(e) = j.record(&line, false) {
                        c.stop_for_safety(fill(
                            "The transfer's own record can't be written: {why}. The files copied so far are fine",
                            &[("why", &explain(&e))],
                        ));
                    }
                }
                entry.target = done.target;
                entry.size = done.size;
                entry.status = done.status.into();
                entry.hash = done.hash;
                entry.detail = done.detail;
                if let Some(o) = done.original {
                    self.done.lock().unwrap().push(o);
                }
            }
            Err(e) => {
                // Files that were only waiting aren't failures.
                if c.is_stopped() && e.raw_os_error().is_none() && e.to_string() == STOPPED_BY_HAND {
                    return;
                }
                entry.detail = explain(&e);
                if let Some(why) = hopeless(&e) {
                    c.stop_for_safety(format!("{why} ({})", shown(&item.src)));
                }
            }
        }
        c.record(entry);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blocks_put_together_give_the_ordinary_blake3() {
        let data = (0..BLOCK * 7 + 12345)
            .map(|i| (i % 251) as u8 ^ (i >> 13) as u8)
            .collect::<Vec<_>>();
        for size in [
            BLOCK + 1,
            BLOCK * 2,
            BLOCK * 2 + 1024,
            BLOCK * 3,
            BLOCK * 5 + 1,
            BLOCK * 6,
            data.len(),
        ] {
            let parts = data[..size]
                .chunks(BLOCK)
                .enumerate()
                .map(|(k, b)| part_sum(b, (k * BLOCK) as u64))
                .collect::<Vec<_>>();
            assert_eq!(
                whole_sum(&parts),
                blake3::hash(&data[..size]).to_hex().as_str()
            );
        }
    }
}
