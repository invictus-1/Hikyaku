//! Copies made-up files below `local/tests`. Tests that move or replace files
//! are marked `ignore`: they run on a test PC only.
use super::{disk::*, *};
use std::os::windows::fs::FileExt;

struct Place {
    root: PathBuf,
    src: PathBuf,
    dst: PathBuf,
    jobs: PathBuf,
}
fn place(name: &str) -> Place {
    let base =
        std::env::var_os("HIKYAKU_TESTS").map_or_else(|| "local/tests".into(), PathBuf::from);
    let root = base.join(format!(
        "{name}-{}-{}",
        std::process::id(),
        ID.fetch_add(1, Relaxed)
    ));
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let p = Place {
        src: root.join("src"),
        dst: root.join("dst"),
        jobs: root.join("jobs"),
        root,
    };
    fs::create_dir(&p.src).unwrap();
    fs::create_dir(&p.dst).unwrap();
    p
}
fn data(n: usize, seed: u64) -> Vec<u8> {
    let mut b = vec![0; n];
    blake3::Hasher::new()
        .update(&seed.to_le_bytes())
        .finalize_xof()
        .fill(&mut b);
    b
}
impl Place {
    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let p = self.src.join(name);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, bytes).unwrap();
        p
    }
    fn job(&self, conflict: Conflict) -> Job {
        Job {
            sources: vec![self.src.clone()],
            destination: self.dst.clone(),
            mode: Mode::Copy,
            conflict,
            algorithm: "BLAKE3".into(),
            workers: 0,
            expected: String::new(),
            originals: Originals::Bin,
        }
    }
    fn out(&self, name: &str) -> PathBuf {
        self.dst.join("src").join(name)
    }
    /// Every file below the destination, with its content.
    fn found(&self) -> Vec<(String, Vec<u8>)> {
        let mut list = vec![];
        let mut pending = vec![self.dst.clone()];
        while let Some(d) = pending.pop() {
            for e in fs::read_dir(d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    pending.push(p);
                } else {
                    let name = p.strip_prefix(&self.dst).unwrap().display().to_string();
                    list.push((name, fs::read(p).unwrap()));
                }
            }
        }
        list.sort();
        list
    }
    fn no_leftovers(&self) {
        for (name, _) in self.found() {
            assert!(!name.contains("hikyaku"), "{name}");
        }
    }
}
fn status(c: &Control, name: &str) -> Entry {
    c.log
        .lock()
        .unwrap()
        .iter()
        .find(|e| e.source.ends_with(name))
        .unwrap_or_else(|| panic!("no entry for {name}"))
        .clone()
}
fn clean(c: &Control) {
    assert_eq!(
        c.failed.load(Relaxed),
        0,
        "{:?}",
        c.log.lock().unwrap().iter().find(|e| e.status == "Failed")
    );
}
const SIZES: [usize; 12] = [
    0,
    1,
    4095,
    4096,
    4097,
    65_537,
    BLOCK - 1,
    BLOCK,
    BLOCK + 1,
    2 * BLOCK,
    3 * BLOCK + 5,
    17 * BLOCK + 4096,
];
use super::engine::BLOCK;

/// A drive that freezes when more than `bears` requests come together.
fn frail(bears: usize, freeze: Duration) -> (Control, Arc<[AtomicUsize; 2]>) {
    let seen = Arc::new([AtomicUsize::new(0), AtomicUsize::new(0)]);
    let mut gauge = Gauge::with(freeze / 2, freeze / 4);
    let count = seen.clone();
    gauge.made_up = Some(Box::new(move |asked| {
        count[0].fetch_add(1, Relaxed);
        if asked > bears {
            count[1].fetch_add(1, Relaxed);
            thread::sleep(freeze);
        }
    }));
    let c = Control {
        gauge: Arc::new(gauge),
        ..Control::default()
    };
    (c, seen)
}
#[test]
fn a_drive_that_freezes_is_asked_for_less_and_everything_arrives() {
    let p = place("frail");
    let small = (0..400).map(|i| (format!("s{i}"), data(500 + i * 7, i as u64)));
    let large = (0..3).map(|i| (format!("l{i}"), data(9 * BLOCK + i, 900 + i as u64)));
    let files = small.chain(large).collect::<Vec<_>>();
    for (name, bytes) in &files {
        p.file(name, bytes);
    }
    let (c, seen) = frail(3, Duration::from_millis(600));
    let mut job = p.job(Conflict::Skip);
    job.workers = 16;
    run_saved(&job, &c, &p.jobs).unwrap();
    clean(&c);
    for (name, bytes) in &files {
        assert!(fs::read(p.out(name)).unwrap() == *bytes, "{name}");
    }
    p.no_leftovers();
    let (all, frozen) = (seen[0].load(Relaxed), seen[1].load(Relaxed));
    // Always 16 at once would freeze it nearly every time.
    assert!(frozen > 0 && frozen * 5 < all, "{frozen} of {all}");
}
#[test]
fn a_stop_doesnt_wait_for_everyones_turn_at_a_frozen_drive() {
    let p = place("frozen");
    for i in 0..64 {
        p.file(&format!("s{i}"), &data(5000, i));
    }
    let (c, _) = frail(0, Duration::from_millis(400));
    let mut job = p.job(Conflict::Skip);
    job.workers = 16;
    let start = Instant::now();
    thread::scope(|s| {
        s.spawn(|| {
            thread::sleep(Duration::from_secs(2));
            assert!(c.gauge.eased().is_some());
            c.stop();
        });
        assert!(run_saved(&job, &c, &p.jobs).is_err());
    });
    // One after the other, all of them would take minutes.
    assert!(start.elapsed() < Duration::from_secs(20), "{:?}", start.elapsed());
    assert_eq!(c.failed.load(Relaxed), 0);
    p.no_leftovers();
}
#[test]
fn small_files_count_for_more_than_their_bytes() {
    let c = Control::default();
    c.total.store(100 << 20, Relaxed);
    c.count.store(301, Relaxed);
    c.bytes.store(100 << 20, Relaxed);
    c.checked.store(100 << 20, Relaxed);
    c.complete.store(1, Relaxed);
    // One large file is through, the 300 empty ones are still to come.
    let (done, whole) = c.progress(true);
    assert_eq!((done * 100 / whole, whole), (25, (100 + 301) << 21));
    c.failed.store(300, Relaxed);
    assert_eq!(c.progress(true), (whole, whole));
    assert_eq!(Control::default().progress(true), (0, 0));
}

#[test]
fn every_size_arrives_with_the_checksum_of_its_content() {
    for alg in ["BLAKE3", "SHA-256", "MD5", "Off"] {
        let p = place("sizes");
        for (i, n) in SIZES.iter().enumerate() {
            p.file(&format!("f{i}.bin"), &data(*n, i as u64));
        }
        let mut job = p.job(Conflict::Skip);
        job.algorithm = alg.into();
        let c = Control::default();
        run_saved(&job, &c, &p.jobs).unwrap();
        clean(&c);
        let total = SIZES.iter().sum::<usize>() as u64;
        assert_eq!(c.bytes.load(Relaxed), total);
        assert_eq!(c.total.load(Relaxed), total);
        if alg != "Off" {
            assert_eq!(c.checked.load(Relaxed), total);
        }
        for (i, n) in SIZES.iter().enumerate() {
            let name = format!("f{i}.bin");
            let bytes = data(*n, i as u64);
            assert_eq!(fs::read(p.out(&name)).unwrap(), bytes, "{alg} {n}");
            let e = status(&c, &name);
            if alg == "Off" {
                assert_eq!((e.status.as_str(), e.hash.as_str()), ("Copied", ""));
            } else {
                let mut h = hasher(alg, false);
                h.update(&bytes);
                assert_eq!((e.status.as_str(), e.hash), ("Verified", h.finish()));
            }
        }
        p.no_leftovers();
        assert!(pending(&p.jobs).unwrap().is_empty());
    }
}

#[test]
fn names_dates_attributes_and_streams_are_kept() {
    let p = place("kept");
    let deep = "ü/飛脚/a folder with quite a long name that goes on and on/".repeat(6);
    let names = [
        "plain.txt".to_owned(),
        "飛脚 🕊.txt".into(),
        format!("{deep}deep.txt"),
        "large.bin".into(),
    ];
    for (i, n) in names.iter().enumerate() {
        let bytes = if n == "large.bin" {
            data(BLOCK * 2 + 77, 5)
        } else {
            data(100, i as u64)
        };
        let f = p.file(n, &bytes);
        fs::write(
            stream_path(&f, ":Zone.Identifier"),
            b"[ZoneTransfer]\r\nZoneId=3",
        )
        .unwrap();
        fs::write(stream_path(&f, ":empty"), b"").unwrap();
        fs::write(stream_path(&f, ":注"), data(9000, 77)).unwrap();
        let basic = Basic {
            created: 130_000_000_000_000_000 + i as i64,
            modified: 131_000_000_000_000_000 + i as i64,
            attributes: FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM,
        };
        basic
            .apply(&File::options().write(true).open(&f).unwrap())
            .unwrap();
    }
    // A name Windows itself can't type.
    fs::write(p.src.join("trailing. "), b"dot").unwrap();
    fs::create_dir(p.src.join("empty folder")).unwrap();
    let dates = Basic {
        created: 129_000_000_000_000_000,
        modified: 129_500_000_000_000_000,
        attributes: FILE_ATTRIBUTE_HIDDEN,
    };
    for d in ["empty folder", "ü", ""] {
        dates.apply_folder(&p.src.join(d)).unwrap();
    }
    let c = Control::default();
    run_saved(&p.job(Conflict::Skip), &c, &p.jobs).unwrap();
    clean(&c);
    for n in &names {
        let (a, b) = (p.src.join(n), p.out(n));
        let (x, y) = (
            Basic::of(&fs::metadata(&a).unwrap()),
            Basic::of(&fs::metadata(&b).unwrap()),
        );
        assert_eq!(format!("{x:?}"), format!("{y:?}"), "{n}");
        for s in ["", ":Zone.Identifier", ":empty", ":注"] {
            assert_eq!(
                fs::read(stream_path(&a, s)).unwrap(),
                fs::read(stream_path(&b, s)).unwrap(),
                "{n}{s}"
            );
        }
        assert_eq!(status(&c, n.rsplit('/').next().unwrap()).status, "Verified");
    }
    assert_eq!(fs::read(p.out("trailing. ")).unwrap(), b"dot");
    for d in ["empty folder", "ü", ""] {
        let m = fs::metadata(p.out(d)).unwrap();
        assert_eq!(m.last_write_time() as i64, dates.modified, "{d}");
        assert_eq!(m.creation_time() as i64, dates.created, "{d}");
        assert!(m.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0);
    }
    // Streams are part of the later check.
    let id = history(&p.jobs).unwrap()[0].id().to_owned();
    let c = Control::default();
    recheck(&p.jobs, &id, &c).unwrap();
    clean(&c);
    let f = p.out("plain.txt");
    Basic::default()
        .apply(
            &File::options()
                .access_mode(FILE_WRITE_ATTRIBUTES)
                .open(&f)
                .unwrap(),
        )
        .unwrap();
    fs::write(stream_path(&f, ":注"), b"other").unwrap();
    let c = Control::default();
    recheck(&p.jobs, &id, &c).unwrap();
    assert_eq!(c.failed.load(Relaxed), 1);
    assert_eq!(status(&c, "plain.txt").status, "Failed");
}

#[test]
fn a_drive_that_returns_something_else_is_noticed() {
    for size in [1, 5000, BLOCK * 3 + 9] {
        let p = place("wrong-once");
        p.file("f.bin", &data(size, 1));
        let c = Control::with(Fault::WrongOnce);
        run_saved(&p.job(Conflict::Skip), &c, &p.jobs).unwrap();
        clean(&c);
        let e = status(&c, "f.bin");
        assert!(e.detail.contains("came back wrong"), "{e:?}");
        assert_eq!(fs::read(p.out("f.bin")).unwrap(), data(size, 1));
        assert_eq!(
            fs::metadata(p.out("f.bin")).unwrap().modified().unwrap(),
            fs::metadata(p.src.join("f.bin"))
                .unwrap()
                .modified()
                .unwrap()
        );

        let p = place("wrong-always");
        p.file("f.bin", &data(size, 1));
        let c = Control::with(Fault::WrongAlways);
        run_saved(&p.job(Conflict::Skip), &c, &p.jobs).unwrap();
        assert_eq!(status(&c, "f.bin").status, "Failed");
        assert!(p.found().is_empty(), "{:?}", p.found().len());
        // It stays open, so that it can be tried again.
        assert_eq!(pending(&p.jobs).unwrap().len(), 1);
    }
}

#[test]
fn one_bad_item_does_not_stop_the_rest() {
    let p = place("mixed");
    for i in 0..40 {
        p.file(&format!("ok{i}"), &data(i * 333, i as u64));
    }
    let locked = p.file("locked", b"in use");
    let _hold = File::options()
        .write(true)
        .share_mode(0)
        .open(&locked)
        .unwrap();
    let elsewhere = p.root.join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    fs::write(elsewhere.join("secret"), b"x").unwrap();
    junction(&p.src.join("link"), &elsewhere);
    // A folder in the way of a file, and a file in the way of a folder.
    p.file("clash", b"file");
    p.file("folder/inside", b"file");
    fs::create_dir_all(p.out("clash")).unwrap();
    fs::write(p.out("folder"), b"mine").unwrap();
    let c = Control::default();
    run_saved(&p.job(Conflict::Both), &c, &p.jobs).unwrap();
    assert_eq!(c.complete.load(Relaxed), 40);
    assert_eq!(c.failed.load(Relaxed), 4);
    assert_eq!(c.count.load(Relaxed), 44);
    assert!(status(&c, "locked").detail.contains("Another program"));
    assert!(status(&c, "link").detail.contains("link"));
    assert_eq!(fs::read(p.out("folder")).unwrap(), b"mine");
    assert!(!fs::exists(p.out("link")).unwrap());
    p.no_leftovers();
}
/// Files and folders kept by OneDrive carry a mark that isn't a link. `tests/testpc/cloud.ps1` makes such a folder up and names it in
/// `HIKYAKU_CLOUD`: `Kept` with `near.txt` in it, both on this PC, and an empty `Into`.
#[test]
#[ignore = "needs a made-up cloud, only in the throwaway Windows"]
fn from_a_cloud_and_into_it() {
    let cloud = PathBuf::from(std::env::var_os("HIKYAKU_CLOUD").unwrap());
    for f in ["Kept", "Kept/near.txt", "Into"] {
        let a = fs::symlink_metadata(cloud.join(f))
            .unwrap()
            .file_attributes();
        println!("{f}: attributes {a:x}");
    }
    let p = place("cloud");
    let mut job = p.job(Conflict::Skip);
    job.sources = vec![cloud.join("Kept")];
    let c = Control::default();
    run_saved(&job, &c, &p.jobs).unwrap();
    clean(&c);
    assert_eq!(fs::read(p.dst.join("Kept/near.txt")).unwrap().len(), 5000);
    p.file("mine.txt", b"mine");
    let mut job = p.job(Conflict::Skip);
    job.destination = cloud.join("Into");
    let c = Control::default();
    run_saved(&job, &c, &p.root.join("jobs2")).unwrap();
    clean(&c);
    assert_eq!(fs::read(cloud.join("Into/src/mine.txt")).unwrap(), b"mine");
}
fn junction(link: &Path, to: &Path) {
    let ok = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J", &shown(link), &shown(to)])
        .stdout(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(ok.success());
}

#[test]
fn a_swapped_folder_sends_nothing_elsewhere() {
    let p = place("swap");
    let small = p.file("a/f", b"private");
    let large = p.file("a/l", &data(BLOCK + 1, 2));
    let elsewhere = p.root.join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    junction(&p.dst.join("a"), &elsewhere);
    let job = p.job(Conflict::Skip);
    let c = Control::default();
    let ctx = Ctx::new(&job, &c, None, p.dst.clone(), "kept".into()).unwrap();
    let item = |src: PathBuf, len| Item {
        rel: Path::new("a").join(src.file_name().unwrap()),
        src,
        len,
        modified: None,
        approved: None,
        proof: None,
    };
    dispatch(
        &ctx,
        &[(0, item(small, 7)), (1, item(large, BLOCK as u64 + 1))],
    )
    .unwrap();
    assert_eq!(c.failed.load(Relaxed), 2);
    assert!(status(&c, "f").detail.contains("redirected"));
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
    // The chosen folder can't be renamed while it is in use.
    let guard = guard_dir(&p.dst).unwrap();
    assert!(fs::rename(&p.dst, p.root.join("other")).is_err());
    drop(guard);
}

#[test]
fn existing_files_are_skipped_numbered_or_asked_about() {
    let p = place("exists");
    for i in 0..3 {
        p.file(&format!("f{i}.txt"), &data(50, i));
    }
    p.file("big.bin", &data(BLOCK + 9, 9));
    fs::create_dir(p.dst.join("src")).unwrap();
    fs::write(p.out("f0.txt"), b"mine").unwrap();
    fs::write(p.out("big.bin"), b"mine too").unwrap();
    let c = Control::default();
    run_saved(&p.job(Conflict::Skip), &c, &p.jobs).unwrap();
    assert_eq!((c.complete.load(Relaxed), c.skipped.load(Relaxed)), (2, 2));
    assert_eq!(c.total.load(Relaxed), 100);
    let c = Control::default();
    run_saved(&p.job(Conflict::Both), &c, &p.jobs).unwrap();
    clean(&c);
    assert_eq!(fs::read(p.out("f0.txt")).unwrap(), b"mine");
    assert_eq!(fs::read(p.out("f0 (2).txt")).unwrap(), data(50, 0));
    assert_eq!(fs::read(p.out("big (2).bin")).unwrap(), data(BLOCK + 9, 9));
    // Asking shows exactly the files in question. Stopping changes nothing.
    let before = p.found();
    let c = Control::default();
    let seen = Mutex::new(0);
    let r = run_interactive(&p.job(Conflict::Ask), &c, &p.jobs, &|rows| {
        *seen.lock().unwrap() = rows.len();
        Ok(Conflict::Ask)
    });
    assert_eq!(r.unwrap_err().to_string(), "Stopped");
    assert_eq!(*seen.lock().unwrap(), 4);
    assert_eq!(p.found(), before);
    // Skipping only copies what is missing.
    p.file("new.txt", b"new");
    let c = Control::default();
    run_interactive(&p.job(Conflict::Ask), &c, &p.jobs, &|_| Ok(Conflict::Skip)).unwrap();
    assert_eq!((c.complete.load(Relaxed), c.skipped.load(Relaxed)), (1, 4));
}

#[test]
fn a_copy_beside_the_original_gets_a_number() {
    let p = place("beside");
    p.file("f.txt", b"1");
    let mut job = p.job(Conflict::Ask);
    job.destination = p.root.clone();
    let c = Control::default();
    run_saved(&job, &c, &p.jobs).unwrap();
    clean(&c);
    assert_eq!(fs::read(p.root.join("src (2)/f.txt")).unwrap(), b"1");
    job.sources = vec![p.src.join("f.txt")];
    job.destination = p.src.clone();
    for n in 2..4 {
        run_saved(&job, &Control::default(), &p.jobs).unwrap();
        assert_eq!(fs::read(p.src.join(format!("f ({n}).txt"))).unwrap(), b"1");
    }
    // Into itself, twice the same, and nothing chosen.
    job.sources = vec![p.src.clone()];
    job.destination = p.src.clone();
    assert!(run(&job, &Control::default()).is_err());
    job.destination = p.dst.clone();
    job.sources = vec![p.src.clone(), p.src.join("f.txt")];
    assert!(run(&job, &Control::default()).is_err());
    assert!(p.found().is_empty());
}

/// Stops a transfer in the middle of its large file.
fn interrupted(p: &Place, at: u64) {
    let c = Control::default();
    let job = p.job(Conflict::Skip);
    thread::scope(|s| {
        let t = s.spawn(|| run_saved(&job, &c, &p.jobs));
        while c.bytes.load(Relaxed) < at && !t.is_finished() {
            thread::yield_now();
        }
        c.set_paused(true);
        c.stop();
        assert_eq!(t.join().unwrap().unwrap_err().to_string(), "Stopped");
    });
}
/// What a killed program leaves behind without a word about it in the record:
/// one of this transfer, and one of another.
fn strays(p: &Place) -> PathBuf {
    let part = p.found().pop().unwrap().0;
    let mark = part.rsplit('-').nth(1).unwrap();
    fs::write(
        p.out(&format!("small.bin.hikyaku-1-1-{mark}-partial")),
        b"sm",
    )
    .unwrap();
    let other = p.out("small.bin.hikyaku-1-1-0123456789abcdef-partial");
    fs::write(&other, b"sm").unwrap();
    other
}
#[test]
fn an_interrupted_large_file_goes_on_and_heals() {
    let p = place("resume");
    let bytes = data(BLOCK * 60 + 123, 3);
    p.file("large.bin", &bytes);
    p.file("small.bin", b"small");
    interrupted(&p, BLOCK as u64 * 20);
    let part = p.found();
    assert_eq!(part.len(), 1);
    assert!(part[0].0.ends_with("-partial"));
    // What a power cut can leave behind: blocks that were never written.
    let file = File::options()
        .write(true)
        .open(p.dst.join(&part[0].0))
        .unwrap();
    file.seek_write(&[0; 5000], 4096 * 3).unwrap();
    file.seek_write(&[7; 100], BLOCK as u64 * 5 + 9).unwrap();
    drop(file);
    let other = strays(&p);
    let id = pending(&p.jobs).unwrap()[0].id().to_owned();
    let c = Control::default();
    resume(&p.jobs, &id, &c).unwrap();
    clean(&c);
    fs::remove_file(other).unwrap();
    assert!(c.reused.load(Relaxed) >= BLOCK as u64 * 10);
    assert_eq!(fs::read(p.out("large.bin")).unwrap(), bytes);
    assert_eq!(fs::read(p.out("small.bin")).unwrap(), b"small");
    p.no_leftovers();
    assert!(pending(&p.jobs).unwrap().is_empty());
}
#[test]
fn a_forgotten_transfer_leaves_only_whole_files() {
    let p = place("forget");
    p.file("large.bin", &data(BLOCK * 60, 3));
    interrupted(&p, BLOCK as u64 * 10);
    assert_eq!(p.found().len(), 1);
    let other = strays(&p);
    let id = pending(&p.jobs).unwrap()[0].id().to_owned();
    assert_eq!(forget(&p.jobs, &id, false).unwrap(), None);
    fs::remove_file(other).unwrap();
    assert!(p.found().is_empty());
    assert!(pending(&p.jobs).unwrap().is_empty());
    assert!(forget(&p.jobs, "../x.job", false).is_err());
}

#[test]
fn any_part_of_the_record_is_enough_to_go_on() {
    // A finished transfer, its record cut at every kind of place.
    let p = place("torn");
    for i in 0..30 {
        p.file(&format!("f{i}"), &data(100 + i, i as u64));
    }
    run_saved(&p.job(Conflict::Both), &Control::default(), &p.jobs).unwrap();
    let path = p.jobs.join(history(&p.jobs).unwrap()[0].id());
    let whole = fs::read(&path).unwrap();
    let lines = whole
        .iter()
        .enumerate()
        .filter(|(_, b)| **b == b'\n')
        .map(|(i, _)| i + 1)
        .collect::<Vec<_>>();
    // Head, items, folders and "planned" come first.
    let planned = lines[3];
    let before = p.found();
    let id = path.file_name().unwrap().to_str().unwrap().to_owned();
    for (n, cut) in [
        planned,
        planned + 1,
        lines[10],
        lines[10] + 40,
        lines[33],
        whole.len() - 1,
    ]
    .into_iter()
    .enumerate()
    {
        let mut torn = whole[..cut].to_vec();
        // Windows can leave zeros where the last lines should be.
        torn.extend(vec![0; n * 700]);
        fs::write(&path, &torn).unwrap();
        let c = Control::default();
        resume(&p.jobs, &id, &c).unwrap();
        clean(&c);
        assert_eq!(c.complete.load(Relaxed), 30);
        assert_eq!(p.found(), before, "cut at {cut}");
        assert!(pending(&p.jobs).unwrap().is_empty());
    }
    // Cut inside the plan: nothing had been copied yet.
    fs::write(&path, &whole[..lines[1]]).unwrap();
    assert!(resume(&p.jobs, &id, &Control::default()).is_err());
    assert!(matches!(
        &pending(&p.jobs).unwrap()[..],
        [Pending::Unavailable { .. }]
    ));
}
#[test]
fn resuming_respects_what_happened_meanwhile() {
    let p = place("meanwhile");
    for i in 0..6 {
        p.file(&format!("f{i}"), &data(100, i as u64));
    }
    run_saved(&p.job(Conflict::Skip), &Control::default(), &p.jobs).unwrap();
    let path = p.jobs.join(history(&p.jobs).unwrap()[0].id());
    let whole = fs::read(&path).unwrap();
    fs::write(&path, &whole[..whole.len() - 1]).unwrap();
    let id = path.file_name().unwrap().to_str().unwrap().to_owned();
    fs::write(p.out("f1"), b"edited by its owner").unwrap();
    fs::rename(p.out("f2"), p.out("gone")).unwrap();
    let c = Control::default();
    resume(&p.jobs, &id, &c).unwrap();
    clean(&c);
    assert_eq!(fs::read(p.out("f1")).unwrap(), b"edited by its owner");
    assert_eq!(status(&c, "f1").status, "Skipped");
    assert_eq!(fs::read(p.out("f2")).unwrap(), data(100, 2));
    // A later check tells what isn't the same any more.
    let c = Control::default();
    recheck(&p.jobs, &id, &c).unwrap();
    assert_eq!(c.failed.load(Relaxed), 1);
    // The confirmed record is bound to what was shown.
    assert!(reviewed_action(&p.jobs, &id, "0", RecoveryAction::Recheck, &c).is_err());
}

#[test]
fn records_cannot_point_outside() {
    let p = place("evil");
    p.file("f", b"1");
    run_saved(&p.job(Conflict::Skip), &Control::default(), &p.jobs).unwrap();
    let path = p.jobs.join(history(&p.jobs).unwrap()[0].id());
    let text = fs::read_to_string(&path).unwrap();
    for bad in [r"..\\f", r"C:\\f", r"\\f"] {
        let edited = text
            .lines()
            .take(4)
            .map(|l| {
                let body = l
                    .rsplit_once('\t')
                    .unwrap()
                    .0
                    .replace(r#""rel":"src\\f""#, &format!(r#""rel":"{bad}""#));
                format!("{body}\t{}\n", blake3::hash(body.as_bytes()).to_hex())
            })
            .collect::<String>();
        assert!(edited.contains(bad));
        fs::write(&path, edited).unwrap();
        let id = path.file_name().unwrap().to_str().unwrap();
        let e = resume(&p.jobs, id, &Control::default()).unwrap_err();
        assert!(e.to_string().contains("outside"), "{e}");
    }
}

#[test]
fn pausing_holds_everything_and_stopping_leaves_no_half_files() {
    let p = place("pause");
    for i in 0..300 {
        p.file(&format!("f{i}"), &data(30_000, i as u64));
    }
    let c = Control::default();
    let job = p.job(Conflict::Skip);
    thread::scope(|s| {
        let t = s.spawn(|| run_saved(&job, &c, &p.jobs));
        while c.bytes.load(Relaxed) == 0 {
            thread::yield_now();
        }
        c.set_paused(true);
        thread::sleep(Duration::from_millis(300));
        let at = c.bytes.load(Relaxed) + c.checked.load(Relaxed);
        thread::sleep(Duration::from_millis(200));
        assert_eq!(at, c.bytes.load(Relaxed) + c.checked.load(Relaxed));
        c.stop();
        assert!(t.join().unwrap().is_err());
    });
    p.no_leftovers();
    for (name, bytes) in p.found() {
        assert_eq!(bytes, fs::read(p.root.join(name)).unwrap());
    }
    let id = pending(&p.jobs).unwrap()[0].id().to_owned();
    let c = Control::default();
    resume(&p.jobs, &id, &c).unwrap();
    clean(&c);
    assert_eq!(p.found().len(), 300);
}

#[test]
fn eight_at_once_make_one_file() {
    let p = place("race");
    p.file("f", b"abc");
    let job = p.job(Conflict::Skip);
    let sum = thread::scope(|s| {
        let runs = (0..8)
            .map(|_| {
                s.spawn(|| {
                    let c = Control::default();
                    run(&job, &c).unwrap();
                    c.complete.load(Relaxed)
                })
            })
            .collect::<Vec<_>>();
        runs.into_iter().map(|r| r.join().unwrap()).sum::<usize>()
    });
    assert_eq!(sum, 1);
    assert_eq!(p.found(), vec![(r"src\f".to_owned(), b"abc".to_vec())]);
}

#[test]
fn testing_only_reads() {
    let p = place("test");
    p.file("a", b"abc");
    p.file("b", &data(BLOCK * 3 + 1, 8));
    let mut job = p.job(Conflict::Skip);
    job.mode = Mode::Test;
    let c = Control::default();
    run(&job, &c).unwrap();
    assert_eq!(status(&c, "a").hash, blake3::hash(b"abc").to_hex().as_str());
    assert_eq!(status(&c, "b").status, "Hashed");
    job.sources = vec![p.src.join("a")];
    job.expected = "0".repeat(64);
    let c = Control::default();
    run(&job, &c).unwrap();
    assert!(status(&c, "a").detail.contains("doesn't match"));
    assert!(p.found().is_empty());
}

#[test]
fn an_unfinished_copy_is_never_lost_sight_of() {
    let p = place("leftover");
    p.file("large.bin", &data(BLOCK * 60, 3));
    interrupted(&p, BLOCK as u64 * 10);
    let part = p.dst.join(&p.found()[0].0);
    let id = pending(&p.jobs).unwrap()[0].id().to_owned();
    let still = |away| {
        let left = forget(&p.jobs, &id, false).unwrap().unwrap();
        assert_eq!((left.folder.as_path(), left.away), (p.dst.as_path(), away));
        assert!(left.why().contains(&shown(&p.dst)));
        assert_eq!(pending(&p.jobs).unwrap().len(), 1, "its record stays");
    };
    // The destination is gone, as on a drive that was pulled out.
    let away = p.root.join("away");
    fs::rename(&p.dst, &away).unwrap();
    still(true);
    fs::rename(&away, &p.dst).unwrap();
    // Another program has it open.
    let held = File::options().read(true).share_mode(1).open(&part).unwrap();
    still(false);
    assert!(part.exists());
    drop(held);
    assert_eq!(forget(&p.jobs, &id, false).unwrap(), None);
    assert!(!part.exists() && pending(&p.jobs).unwrap().is_empty());
    // Whoever wants it can let go of the record alone.
    interrupted(&p, BLOCK as u64 * 10);
    let id = pending(&p.jobs).unwrap()[0].id().to_owned();
    fs::rename(&p.dst, &away).unwrap();
    assert!(forget(&p.jobs, &id, true).unwrap().is_some());
    assert!(pending(&p.jobs).unwrap().is_empty());
}

#[test]
fn small_helpers() {
    let name = |s: &str| fold(s.encode_utf16());
    assert_eq!(name("Datei"), name("dATEI"));
    assert_ne!(name("straße"), name("STRASSE"));
    assert!(below(Path::new(r"C:\a\B"), Path::new(r"c:\A")));
    assert!(!below(Path::new(r"C:\ab"), Path::new(r"C:\a")));
    assert_eq!(shown(Path::new(r"\\?\C:\x")), r"C:\x");
    assert_eq!(shown(Path::new(r"\\?\UNC\s\x")), r"\\s\x");
    let long = "字".repeat(80);
    assert!(unique(Path::new(&long), "partial").to_string_lossy().len() <= 255);
}

#[test]
fn a_record_from_an_early_preview_is_named_and_can_go() {
    let p = place("early");
    fs::create_dir(&p.jobs).unwrap();
    let body = r#"{"Plan":{"version":2}}"#;
    let line = format!("{body}\t{}\n", blake3::hash(body.as_bytes()).to_hex());
    fs::write(p.jobs.join("5-1.job"), line).unwrap();
    fs::write(p.jobs.join("6-1.job"), b"").unwrap();
    let list = history(&p.jobs).unwrap();
    assert_eq!(list.len(), 2);
    for entry in &list {
        assert!(matches!(entry, Pending::Unavailable { .. }));
        assert!(resume(&p.jobs, entry.id(), &Control::default()).is_err());
        assert_eq!(forget(&p.jobs, entry.id(), false).unwrap(), None);
    }
    assert!(history(&p.jobs).unwrap().is_empty());
}

// From here on files are moved or replaced: test PC only.

#[test]
#[ignore = "test PC"]
fn replaced_files_keep_their_names_in_one_folder() {
    let p = place("replace");
    p.file("sub/a.txt", b"new a");
    p.file("big.bin", &data(BLOCK + 3, 1));
    fs::create_dir_all(p.out("sub")).unwrap();
    fs::write(p.out("sub/a.txt"), b"old a").unwrap();
    fs::write(p.out("big.bin"), b"old big").unwrap();
    // The question is answered, but one of the files changed after it.
    let c = Control::default();
    run_interactive(&p.job(Conflict::Ask), &c, &p.jobs, &|_| {
        fs::write(p.out("big.bin"), b"changed in the meantime").unwrap();
        Ok(Conflict::Replace)
    })
    .unwrap();
    assert_eq!(fs::read(p.out("sub/a.txt")).unwrap(), b"new a");
    assert_eq!(
        fs::read(p.out("big.bin")).unwrap(),
        b"changed in the meantime"
    );
    assert!(status(&c, "big.bin").detail.contains("after the question"));
    let kept = p
        .found()
        .into_iter()
        .filter(|(n, _)| n.starts_with("Replaced files"))
        .collect::<Vec<_>>();
    assert_eq!(kept.len(), 1);
    assert!(kept[0].0.ends_with(r"src\sub\a.txt"));
    assert_eq!(kept[0].1, b"old a");
    p.no_leftovers();
    // Only older files are replaced.
    let old = std::time::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    File::options()
        .write(true)
        .open(p.out("big.bin"))
        .unwrap()
        .set_modified(old)
        .unwrap();
    let c = Control::default();
    run_saved(&p.job(Conflict::Newer), &c, &p.jobs).unwrap();
    assert_eq!((c.complete.load(Relaxed), c.skipped.load(Relaxed)), (1, 1));
    assert_eq!(fs::read(p.out("big.bin")).unwrap(), data(BLOCK + 3, 1));
}
#[test]
#[ignore = "test PC"]
fn a_replacement_cut_in_the_middle_loses_nothing() {
    for size in [10, BLOCK + 10] {
        let p = place("between");
        p.file("f", &data(size, 1));
        fs::create_dir(p.dst.join("src")).unwrap();
        fs::write(p.out("f"), b"old").unwrap();
        let c = Control::with(Fault::BetweenRenames);
        run_interactive(&p.job(Conflict::Ask), &c, &p.jobs, &|_| {
            Ok(Conflict::Replace)
        })
        .unwrap();
        assert_eq!(c.failed.load(Relaxed), 1);
        assert!(
            p.found()
                .iter()
                .any(|(n, b)| n.starts_with("Replaced") && b == b"old")
        );
        let id = pending(&p.jobs).unwrap()[0].id().to_owned();
        let c = Control::default();
        resume(&p.jobs, &id, &c).unwrap();
        clean(&c);
        assert_eq!(fs::read(p.out("f")).unwrap(), data(size, 1));
        assert!(
            p.found()
                .iter()
                .any(|(n, b)| n.starts_with("Replaced") && b == b"old")
        );
        p.no_leftovers();
    }
}
fn move_job(p: &Place, originals: Originals) -> Job {
    let mut job = p.job(Conflict::Skip);
    job.mode = Mode::Move;
    job.originals = originals;
    job
}
/// Seen in the killed-transfer test on 2026-12-30: 1 of about 25 said "It isn't there any more", though the file had arrived.
#[test]
#[ignore = "test PC"]
fn a_move_cut_off_before_it_was_written_down_is_found() {
    for (conflict, before) in [
        (Conflict::Skip, None),
        (Conflict::Both, Some("f (2)")),
        (Conflict::Newer, Some("f")),
    ] {
        let p = place("unrecorded");
        p.file("f", b"moved");
        p.file("g", b"other");
        fs::create_dir(p.dst.join("src")).unwrap();
        if before.is_some() {
            fs::write(p.out("f"), b"older").unwrap();
            let old = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
            let f = File::options().write(true).open(p.out("f")).unwrap();
            f.set_modified(old).unwrap();
        }
        let mut job = move_job(&p, Originals::Delete);
        job.conflict = conflict;
        // One of the two arrives without being written down.
        let c = Control::with(Fault::Unrecorded);
        run_saved(&job, &c, &p.jobs).unwrap();
        assert_eq!(c.failed.load(Relaxed), 1);
        let id = pending(&p.jobs).unwrap()[0].id().to_owned();
        let c = Control::default();
        resume(&p.jobs, &id, &c).unwrap();
        clean(&c);
        assert_eq!(status(&c, "f").status, "Moved");
        let new = if before.is_some_and(|b| b != "f") { "f (2)" } else { "f" };
        assert_eq!(fs::read(p.out(new)).unwrap(), b"moved");
        assert_eq!(fs::read(p.out("g")).unwrap(), b"other");
        let kept = p.found().iter().any(|(_, b)| b == b"older");
        assert_eq!(kept, before.is_some());
        assert!(!p.src.exists());
    }
    // What is there may also be another file. Then it stays a fault.
    let p = place("not-ours");
    p.file("f", b"moved");
    fs::create_dir(p.dst.join("src")).unwrap();
    let c = Control::with(Fault::Unrecorded);
    run_saved(&move_job(&p, Originals::Delete), &c, &p.jobs).unwrap();
    fs::write(p.out("f"), b"wrong").unwrap();
    let id = pending(&p.jobs).unwrap()[0].id().to_owned();
    let c = Control::default();
    resume(&p.jobs, &id, &c).unwrap();
    assert_eq!(c.failed.load(Relaxed), 1);
    assert_eq!(fs::read(p.out("f")).unwrap(), b"wrong");
}
#[test]
#[ignore = "test PC"]
fn a_move_on_one_drive_is_a_rename() {
    let p = place("rename");
    p.file("a/f", b"1");
    p.file("b", &data(BLOCK * 2, 1));
    let id = Identity::of(&File::open(p.src.join("b")).unwrap()).unwrap();
    let c = Control::default();
    run_saved(&move_job(&p, Originals::Bin), &c, &p.jobs).unwrap();
    clean(&c);
    assert!(!p.src.exists());
    assert_eq!(Identity::of(&File::open(p.out("b")).unwrap()).unwrap(), id);
    // Into a folder that is there already: file by file.
    p.file("a/f", b"second");
    p.file("a/g", b"g");
    let c = Control::default();
    run_saved(&move_job(&p, Originals::Bin), &c, &p.jobs).unwrap();
    assert_eq!((c.complete.load(Relaxed), c.skipped.load(Relaxed)), (1, 1));
    assert_eq!(fs::read(p.out("a/f")).unwrap(), b"1");
    assert_eq!(fs::read(p.src.join("a/f")).unwrap(), b"second");
    assert!(!p.src.join("a/g").exists());
}
/// 69,000 folders stood at 0 % for minutes: Windows was asked about the drive of each one.
#[test]
#[ignore = "test PC"]
fn many_folders_are_not_asked_about_one_by_one() {
    let p = place("folders");
    // There already, so that it goes file by file.
    fs::create_dir_all(p.out("")).unwrap();
    for i in 0..4000 {
        p.file(&format!("{}/{i}/f", i % 40), b"1");
    }
    let c = Control {
        timings: Some(Timings::default()),
        ..Default::default()
    };
    let begin = Instant::now();
    run_saved(&move_job(&p, Originals::Bin), &c, &p.jobs).unwrap();
    let (all, setup) = (
        begin.elapsed(),
        c.timings.as_ref().unwrap().setup_ns.load(Relaxed),
    );
    clean(&c);
    assert_eq!(c.complete.load(Relaxed), 4000);
    let each = Duration::from_nanos(setup / 4000);
    println!("before the first file: {each:?} for each folder, all of it {all:?}");
    assert!(
        each < Duration::from_micros(700),
        "{each:?} for each folder"
    );
}
#[test]
#[ignore = "test PC"]
fn originals_that_stay_are_copied_on_one_drive_too() {
    let p = place("stay");
    let big = data(BLOCK * 2 + 5, 1);
    let whole = |c: &Control, files: usize| {
        clean(c);
        assert_eq!(fs::read(p.src.join("b")).unwrap(), big);
        assert_eq!(fs::read(p.src.join("a/f")).unwrap(), b"1");
        assert!(p.src.join("empty").is_dir());
        assert_eq!(fs::read(p.out("b")).unwrap(), big);
        assert!(p.out("empty").is_dir());
        assert_eq!(status(c, "b").status, "Verified");
        let f = c.farewell.lock().unwrap().clone().unwrap();
        assert_eq!((f.gone, f.kept), (0, files));
        assert!(pending(&p.jobs).unwrap().is_empty());
        p.no_leftovers();
    };
    p.file("a/f", b"1");
    p.file("b", &big);
    fs::create_dir(p.src.join("empty")).unwrap();
    // Nothing is there yet: a whole folder would only get a new name.
    let c = Control::default();
    run_saved(&move_job(&p, Originals::Keep), &c, &p.jobs).unwrap();
    whole(&c, 2);
    assert!(c.checked.load(Relaxed) >= big.len() as u64, "read back");
    // The folder is there: file by file, one of them skipped, and nothing cleared away.
    fs::remove_file(p.out("b")).unwrap();
    let c = Control::default();
    run_saved(&move_job(&p, Originals::Keep), &c, &p.jobs).unwrap();
    whole(&c, 1);
    assert_eq!(c.skipped.load(Relaxed), 1);
    let c = Control::default();
    run_saved(&move_job(&p, Originals::Keep), &c, &p.jobs).unwrap();
    assert_eq!(c.skipped.load(Relaxed), 2);
    assert!(p.src.join("empty").is_dir() && p.src.join("b").is_file());
    // Replacing puts the old one aside and keeps the new one's original.
    fs::write(p.out("b"), b"old").unwrap();
    let mut job = move_job(&p, Originals::Keep);
    job.conflict = Conflict::Ask;
    let c = Control::default();
    run_interactive(&job, &c, &p.jobs, &|_| Ok(Conflict::Replace)).unwrap();
    whole(&c, 2);
    // Two names of one file are no reason to refuse.
    fs::hard_link(p.src.join("b"), p.src.join("c")).unwrap();
    job.conflict = Conflict::Both;
    let c = Control::default();
    run_saved(&job, &c, &p.jobs).unwrap();
    clean(&c);
    assert!(p.src.join("c").is_file() && p.out("b (2)").is_file() && p.out("c").is_file());
}
#[test]
#[ignore = "test PC"]
fn originals_that_stay_also_stay_after_an_interruption() {
    let p = place("stay-later");
    let bytes = data(BLOCK * 60, 4);
    p.file("large", &bytes);
    p.file("small", b"small");
    let c = Control::default();
    let job = move_job(&p, Originals::Keep);
    thread::scope(|s| {
        let t = s.spawn(|| run_saved(&job, &c, &p.jobs));
        while c.bytes.load(Relaxed) < BLOCK as u64 * 10 && !t.is_finished() {
            thread::yield_now();
        }
        c.stop();
        assert_eq!(t.join().unwrap().unwrap_err().to_string(), "Stopped");
    });
    let id = pending(&p.jobs).unwrap()[0].id().to_owned();
    let c = Control::default();
    resume(&p.jobs, &id, &c).unwrap();
    clean(&c);
    assert_eq!(fs::read(p.src.join("large")).unwrap(), bytes);
    assert_eq!(fs::read(p.src.join("small")).unwrap(), b"small");
    assert_eq!(fs::read(p.out("large")).unwrap(), bytes);
    assert_eq!(fs::read(p.out("small")).unwrap(), b"small");
    assert_eq!(c.farewell.lock().unwrap().clone().unwrap().gone, 0);
    p.no_leftovers();
}
/// How many things are in the Recycle Bin of a drive.
fn in_the_bin(drive: &str) -> usize {
    fs::read_dir(format!("{drive}\\$Recycle.Bin"))
        .into_iter()
        .flatten()
        .filter_map(|d| fs::read_dir(d.ok()?.path()).ok())
        .flatten()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("$R")
        })
        .count()
}
/// One file that stayed sent 258,000 others to the bin one by one, for more than an hour, and Stop did nothing meanwhile.
#[test]
#[ignore = "test PC"]
fn one_file_that_stays_leaves_the_folders_beside_it_whole() {
    let p = other("beside");
    for i in 0..600 {
        p.file(&format!("a/whole/{}/f{i}", i % 5), b"1");
    }
    p.file("a/mixed/goes", b"2");
    fs::create_dir_all(p.src.join("a/empty/inside")).unwrap();
    let twice = p.file("a/mixed/twice", b"3");
    fs::hard_link(&twice, p.root.join("its other name")).unwrap();
    let drive = shown(&p.src)[..2].to_owned();
    let before = in_the_bin(&drive);
    let c = Control::default();
    run_saved(&move_job(&p, Originals::Bin), &c, &p.jobs).unwrap();
    assert_eq!(c.failed.load(Relaxed), 1);
    let f = c.farewell.lock().unwrap().clone().unwrap();
    assert_eq!((f.gone, f.kept), (601, 0), "{f:?}");
    assert_eq!(fs::read(&twice).unwrap(), b"3");
    let left = |d: &str| fs::read_dir(p.src.join(d)).unwrap().count();
    assert_eq!(
        (left("a"), left("a/mixed")),
        (1, 1),
        "empty folders go, too"
    );
    // The folder "whole", and the file "goes".
    assert_eq!(in_the_bin(&drive) - before, 2);
    // After Stop nothing more goes.
    let file = p.file("still here", b"4");
    let c = Control::default();
    c.stop();
    originals::to_bin(&c, &[&file]);
    assert!(file.exists());
}
/// Needs a second drive in HIKYAKU_OTHER.
fn other(name: &str) -> Place {
    let mut p = place(name);
    let base = PathBuf::from(std::env::var_os("HIKYAKU_OTHER").expect("a second drive"));
    let dst = base.join(p.root.file_name().unwrap());
    fs::create_dir_all(&dst).unwrap();
    p.dst = dst.canonicalize().unwrap();
    p
}
#[test]
#[ignore = "test PC"]
fn originals_go_only_when_their_copies_are_proven() {
    for how in [Originals::Bin, Originals::Delete, Originals::Keep] {
        let p = other("move");
        for i in 0..20 {
            p.file(&format!("d{}/f{i}", i % 3), &data(i * 1000, i as u64));
        }
        p.file("big", &data(BLOCK * 3, 1));
        let c = Control::default();
        run_saved(&move_job(&p, how), &c, &p.jobs).unwrap();
        clean(&c);
        let f = c.farewell.lock().unwrap().clone().unwrap();
        assert_eq!(p.found().len(), 21);
        if how == Originals::Keep {
            assert_eq!((f.gone, f.kept), (0, 21));
            assert!(p.src.join("big").exists());
        } else {
            assert_eq!((f.gone, f.kept), (21, 0), "{f:?}");
            assert!(!p.src.exists());
            assert_eq!(status(&c, "big").status, "Moved");
        }
        assert!(pending(&p.jobs).unwrap().is_empty());
    }
    // A copy that can't be proven keeps its original.
    let p = other("move-bad");
    p.file("f", b"only one");
    let c = Control::with(Fault::WrongAlways);
    run_saved(&move_job(&p, Originals::Delete), &c, &p.jobs).unwrap();
    assert_eq!(c.failed.load(Relaxed), 1);
    assert_eq!(fs::read(p.src.join("f")).unwrap(), b"only one");
    assert!(p.found().is_empty());
}
#[test]
#[ignore = "test PC"]
fn a_move_cut_before_its_end_finishes_later() {
    let p = other("move-later");
    for i in 0..10 {
        p.file(&format!("f{i}"), &data(500, i as u64));
    }
    // Copied and recorded, but the originals are still there.
    run_saved(&move_job(&p, Originals::Keep), &Control::default(), &p.jobs).unwrap();
    let path = p.jobs.join(history(&p.jobs).unwrap()[0].id());
    let whole = fs::read(&path).unwrap();
    let text = String::from_utf8(whole).unwrap();
    let edited = text
        .lines()
        .filter(|l| !l.starts_with("\"Closed\""))
        .map(|l| {
            let body = l
                .rsplit_once('\t')
                .unwrap()
                .0
                .replace("\"keep\"", "\"delete\"");
            format!("{body}\t{}\n", blake3::hash(body.as_bytes()).to_hex())
        })
        .collect::<String>();
    fs::write(&path, edited).unwrap();
    // One copy was damaged and one original changed since.
    fs::write(p.out("f3"), vec![1; 500]).unwrap();
    fs::write(p.src.join("f4"), vec![2; 500]).unwrap();
    let id = path.file_name().unwrap().to_str().unwrap();
    let c = Control::default();
    resume(&p.jobs, id, &c).unwrap();
    assert_eq!(status(&c, "f3").status, "Failed");
    let left = (0..10)
        .filter(|i| p.src.join(format!("f{i}")).exists())
        .collect::<Vec<_>>();
    assert_eq!(left, [3, 4]);
}
/// As in the window and as Windows counts: 1,024 to a step.
#[test]
fn sizes_as_in_the_window() {
    for (n, text) in [
        (0, "0 B"),
        (1023, "1023 B"),
        (1024, "1.0 KiB"),
        (1_000_000, "977 KiB"),
        (5 << 30, "5.0 GiB"),
        (420 << 30, "420 GiB"),
        (1862 << 30, "1.8 TiB"),
    ] {
        assert_eq!(super::size_text(n), text);
    }
}
