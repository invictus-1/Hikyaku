//! Interrupts transfers in the worst ways and proves that no file is lost.
//!
//! torture <copy|move|replace> <folder for originals> <folder for copies> <rounds> [kill|full|pull=<disk image>] [bin|delete]
//!
//! It starts `trial`, which lies beside it, on made-up files:
//! kill: ends it at a random moment, up to three times in a row, also while it resumes.
//! full: leaves too little room on the drive, then makes room.
//! pull: takes the drive away in the middle, and brings it back.
//!
//! After every interruption each file must still exist, whole, at one place at
//! least, and nothing may carry a final name that isn't whole. In the end
//! everything must have arrived. Everything but `copy` belongs on a test PC.
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant, SystemTime},
};

struct Chance(u64);
impl Chance {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}
fn content(seed: u64, len: usize) -> Vec<u8> {
    let mut b = vec![0; len];
    blake3::Hasher::new()
        .update(&seed.to_le_bytes())
        .finalize_xof()
        .fill(&mut b);
    b
}
type Files = HashMap<PathBuf, blake3::Hash>;
/// Everything below a folder. A drive that is away has nothing.
fn all(root: &Path) -> Files {
    let mut found = Files::new();
    let mut open = vec![root.to_owned()];
    while let Some(dir) = open.pop() {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                open.push(p);
            } else {
                let bytes = again(|| fs::read(&p));
                found.insert(
                    p.strip_prefix(root).unwrap().to_owned(),
                    blake3::hash(&bytes),
                );
            }
        }
    }
    found
}
/// A scanner or an ended program may still hold a file for a moment.
fn again<T>(mut f: impl FnMut() -> io::Result<T>) -> T {
    let start = Instant::now();
    loop {
        match f() {
            Ok(v) => return v,
            Err(e) if start.elapsed() > Duration::from_secs(20) => panic!("{e}"),
            Err(_) => sleep(Duration::from_millis(50)),
        }
    }
}
fn unfinished(p: &Path) -> bool {
    let n = p.file_name().unwrap().to_string_lossy();
    n.contains(".hikyaku-") && n.ends_with("-partial")
}
fn powershell(line: &str) {
    let done = Command::new("powershell")
        .args(["-NoProfile", "-Command", line])
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert!(done.success(), "{line}");
}

/// A PowerShell that has everything loaded and waits: starting one takes longer than the whole transfer on a slow PC, and then
/// the drive would go when there is nothing left to interrupt.
struct Ready(Child);
impl Ready {
    fn new(prepare: &str, line: &str) -> Self {
        let mut child = Command::new("powershell")
            .args(["-NoProfile", "-Command"])
            .arg(format!("$ErrorActionPreference = 'Stop'; {prepare} | Out-Null; [Console]::Out.WriteLine('ready'); [void][Console]::In.ReadLine(); {line}"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut said = String::new();
        io::BufReader::new(child.stdout.as_mut().unwrap())
            .read_line(&mut said)
            .unwrap();
        assert_eq!(said.trim(), "ready");
        Self(child)
    }
    fn go(mut self) {
        self.0.stdin.take().unwrap().write_all(b"\n").unwrap();
        assert!(self.0.wait().unwrap().success(), "pulling the drive");
    }
}

struct Round {
    replace: bool,
    moving: bool,
    src: PathBuf,
    dst: PathBuf,
    jobs: PathBuf,
    /// Below the destination: what has to arrive, and what was there before.
    new: Files,
    old: Files,
}
impl Round {
    fn make(kind: &str, from: &Path, to: &Path, n: u64, chance: &mut Chance) -> Self {
        let name = format!("t{}-{n}", std::process::id());
        let (root, dst) = (from.join(&name), to.join(format!("{name}-to")));
        let r = Self {
            replace: kind == "replace",
            moving: kind == "move" || (kind == "replace" && n % 2 == 1),
            src: root.join("things"),
            jobs: root.join("jobs"),
            dst,
            new: Files::new(),
            old: Files::new(),
        };
        let (mut new, mut old) = (Files::new(), Files::new());
        for i in 0..60 {
            let len = match i {
                0 => 120_000_000 + chance.below(9_000_000),
                1..6 => 1_000_000 + chance.below(24_000_000),
                _ => chance.below(90_000),
            } as usize;
            let rel = PathBuf::from("things").join(format!("f{}/file {i}.bin", i % 7));
            let p = root.join(&rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            let bytes = content(chance.below(u64::MAX), len);
            fs::write(&p, &bytes).unwrap();
            new.insert(rel.clone(), blake3::hash(&bytes));
            if r.replace && i % 2 == 0 {
                let p = r.dst.join(&rel);
                fs::create_dir_all(p.parent().unwrap()).unwrap();
                let bytes = content(chance.below(u64::MAX), 1 + len / 3);
                fs::write(&p, &bytes).unwrap();
                let past = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
                File::options()
                    .write(true)
                    .open(&p)
                    .unwrap()
                    .set_modified(past)
                    .unwrap();
                old.insert(rel, blake3::hash(&bytes));
            }
        }
        fs::create_dir_all(&r.dst).unwrap();
        Self { new, old, ..r }
    }
    fn start(&self, originals: &str) -> Child {
        let mut c = trial();
        c.arg(if self.moving { "move" } else { "copy" });
        c.arg(&self.src).arg(&self.dst).args(["BLAKE3", "0"]);
        c.arg(if self.replace { "newer" } else { "skip" });
        c.arg(originals).arg(&self.jobs).spawn().unwrap()
    }
    fn resume(&self) -> Child {
        trial().arg("resume").arg(&self.jobs).spawn().unwrap()
    }
    /// Everything at the destination. On a full exFAT drive Windows left a whole
    /// folder out of its lists for about a minute (2026-12-23), though every file in
    /// it was there and right. What a list lacks is asked for by its name as well.
    fn there(&self) -> Files {
        let mut there = all(&self.dst);
        for rel in self.new.keys().chain(self.old.keys()) {
            if !there.contains_key(rel)
                && let Ok(bytes) = fs::read(self.dst.join(rel))
            {
                println!("not in Windows' list, but there: {}", rel.display());
                there.insert(rel.clone(), blake3::hash(&bytes));
            }
        }
        there
    }
    /// Nothing is lost, and what looks finished is finished.
    fn check(&self, away: bool) {
        let here = all(self.src.parent().unwrap());
        let there = self.there();
        for (rel, hash) in &self.new {
            let left = here.get(rel) == Some(hash);
            let arrived = there.get(rel) == Some(hash);
            assert!(left || arrived || away, "LOST {}", rel.display());
            assert!(left || self.moving, "ORIGINAL GONE {}", rel.display());
            if let Some(h) = here.get(rel) {
                assert!(h == hash, "ORIGINAL CHANGED {}", rel.display());
            }
        }
        for (rel, hash) in there.iter().filter(|(p, _)| !unfinished(p)) {
            let known = self.new.get(rel) == Some(hash) || self.old.get(rel) == Some(hash);
            let aside = rel.starts_with("things")
                || self.old.iter().any(|(p, h)| h == hash && rel.ends_with(p));
            assert!(
                known || (aside && !self.new.contains_key(rel)),
                "NOT WHOLE {}",
                rel.display()
            );
        }
        for (rel, hash) in &self.old {
            let safe = there.iter().any(|(p, h)| h == hash && p.ends_with(rel));
            assert!(safe || away, "OLD ONE LOST {}", rel.display());
        }
    }
    fn arrived(&self, originals: &str) {
        self.check(false);
        let there = self.there();
        for (rel, hash) in &self.new {
            assert_eq!(there.get(rel), Some(hash), "MISSING {}", rel.display());
        }
        assert!(!there.keys().any(|p| unfinished(p)), "leftovers");
        assert_eq!(there.len(), self.new.len() + self.old.len());
        assert_eq!(
            self.src.exists(),
            !self.moving,
            "originals with {originals}"
        );
    }
}
fn trial() -> Command {
    let mut c = Command::new(std::env::current_exe().unwrap().with_file_name("trial.exe"));
    c.stdout(Stdio::null());
    c
}
/// Ends it after a while. True if it was ended before it was done.
fn cut(mut child: Child, after: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < after {
        if child.try_wait().unwrap().is_some() {
            return false;
        }
        sleep(Duration::from_millis(1));
    }
    let _ = child.kill();
    child.wait().unwrap();
    true
}
fn finish(mut child: Child) -> i32 {
    let start = Instant::now();
    loop {
        if let Some(s) = child.try_wait().unwrap() {
            return s.code().unwrap();
        }
        if start.elapsed() > Duration::from_secs(120) {
            let _ = child.kill();
            panic!("HANGS");
        }
        sleep(Duration::from_millis(5));
    }
}
fn main() {
    let a = std::env::args().collect::<Vec<_>>();
    let (from, to) = (Path::new(&a[2]), Path::new(&a[3]));
    let rounds = a[4].parse::<u64>().unwrap();
    let how = a.get(5).map_or("kill", String::as_str);
    let originals = a.get(6).map_or("delete", String::as_str);
    fs::create_dir_all(from).unwrap();
    fs::create_dir_all(to).unwrap();
    let mut chance = Chance(0x9e37_79b9_7f4a_7c15 ^ u64::from(std::process::id()));
    let (mut cuts, mut longest) = (0, 900);
    for n in 0..rounds {
        let r = Round::make(&a[1], from, to, n, &mut chance);
        if how == "kill" {
            let mut child = r.start(originals);
            for _ in 0..3 {
                let began = Instant::now();
                let ended = cut(child, Duration::from_millis(chance.below(longest)));
                if ended {
                    cuts += 1;
                } else {
                    // Most cuts should hit the middle.
                    longest = (began.elapsed().as_millis() as u64).max(60);
                }
                r.check(false);
                child = r.resume();
            }
            // Cut before it wrote its plan: nothing happened yet, so it starts again.
            match finish(child) {
                3 if r.arrives_not() => assert_eq!(finish(r.start(originals)), 0),
                code => assert!(code == 0 || code == 3, "the last resume failed"),
            }
        } else if how == "full" {
            // Enough room at first. It goes while the copies are being made.
            let filler = to.join("filler.bin");
            let mut used = free(to).saturating_sub(r.size() + 60_000_000);
            let file = File::create(&filler).unwrap();
            file.set_len(used).unwrap();
            let child = r.start(originals);
            let start = Instant::now();
            while count(&r.dst) == r.old.len() && start.elapsed().as_secs() < 5 {
                sleep(Duration::from_millis(1));
            }
            used += free(to).saturating_sub(chance.below(30_000_000));
            let _ = file.set_len(used);
            drop(file);
            if finish(child) != 0 {
                cuts += 1;
            }
            r.check(false);
            fs::remove_file(&filler).unwrap();
            match finish(r.resume()) {
                3 if r.arrives_not() => assert_eq!(finish(r.start(originals)), 0),
                code => assert!(code == 0 || code == 3, "resume with room again"),
            }
        } else if let Some(image) = how.strip_prefix("pull=") {
            let pull = Ready::new(
                &format!("Get-DiskImage -ImagePath '{image}'"),
                &format!("Dismount-DiskImage -ImagePath '{image}'"),
            );
            let mut child = r.start(originals);
            sleep(Duration::from_millis(chance.below(500)));
            pull.go();
            if child.try_wait().unwrap().is_none() || finish(child) != 0 {
                cuts += 1;
            }
            r.check(true);
            powershell(&format!("Mount-DiskImage -ImagePath '{image}'"));
            again(|| fs::metadata(to));
            r.check(false);
            match finish(r.resume()) {
                3 if r.arrives_not() => assert_eq!(finish(r.start(originals)), 0),
                code => assert!(code == 0 || code == 3, "resume after the drive came back"),
            }
        }
        r.arrived(originals);
        // Only what this round made itself.
        again(|| fs::remove_dir_all(r.jobs.parent().unwrap()));
        again(|| fs::remove_dir_all(&r.dst));
    }
    assert!(rounds < 3 || cuts > 0, "nothing was ever interrupted");
    println!(
        "{rounds} rounds of {} with {how}: {cuts} interruptions, nothing lost",
        a[1]
    );
}
/// How many files there are below a folder.
fn count(root: &Path) -> usize {
    let entries = fs::read_dir(root).into_iter().flatten().flatten();
    entries
        .map(|e| {
            if e.path().is_dir() {
                count(&e.path())
            } else {
                1
            }
        })
        .sum()
}
impl Round {
    fn size(&self) -> u64 {
        let root = self.src.parent().unwrap();
        let sizes = self.new.keys();
        sizes
            .map(|p| fs::metadata(root.join(p)).unwrap().len())
            .sum()
    }
    fn arrives_not(&self) -> bool {
        let there = self.there();
        self.new
            .iter()
            .any(|(rel, hash)| there.get(rel) != Some(hash))
    }
}
fn free(folder: &Path) -> u64 {
    use std::os::windows::ffi::OsStrExt;
    let path = folder
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let mut n = 0;
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut n,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    assert_ne!(ok, 0);
    n
}
