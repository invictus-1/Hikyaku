//! Build this example against both revisions. The only write mode creates
//! a fresh fixture under local/. Audit never resumes, copies or edits a job.
use hikyaku::transfer::*;
use std::{
    fs::{self, File},
    io::Write,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::atomic::Ordering::Relaxed,
    time::{SystemTime, UNIX_EPOCH},
};

fn put(path: &Path, data: &[u8]) {
    let mut file = File::create_new(path).unwrap();
    file.write_all(data).unwrap();
    file.sync_all().unwrap();
}

fn seed(local: &Path) {
    let tag = format!(
        "upgrade-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let root = local.join(&tag);
    fs::create_dir(&root).unwrap();
    println!("{tag}");
    let jobs = root.join("jobs");
    let input = root.join("input");
    fs::create_dir(&input).unwrap();
    let data = input.join("飛脚.txt");
    put(&data, b"original bytes");
    put(
        &input.join("飛脚.txt:Zone.Identifier"),
        b"[ZoneTransfer]\r\nZoneId=3",
    );
    let blocked = input.join("busy.bin");
    put(&blocked, b"locked");
    for (index, alg) in ["BLAKE3", "SHA-256", "BLAKE3"].iter().enumerate() {
        let dest = root.join(format!("out-{index}"));
        fs::create_dir(&dest).unwrap();
        let mut sources = vec![data.clone()];
        let _lock = if index == 2 {
            sources.push(blocked.clone());
            Some(
                File::options()
                    .read(true)
                    .share_mode(0)
                    .open(&blocked)
                    .unwrap(),
            )
        } else {
            None
        };
        let job = Job {
            sources,
            destination: dest,
            mode: Mode::Copy,
            conflict: Conflict::Skip,
            algorithm: alg.to_string(),
            workers: 1,
            expected: String::new(),
        };
        let c = Control::default();
        run_saved(&job, &c, &jobs).unwrap();
        assert_eq!(c.complete.load(Relaxed), 1);
        assert_eq!(c.failed.load(Relaxed), usize::from(index == 2));
    }
    audit(&root);
}

fn audit(root: &Path) {
    let jobs = root.join("jobs");
    let rows = history(&jobs).unwrap();
    assert_eq!(rows.len(), 3);
    let mut counts = [0; 3];
    for row in rows {
        let Pending::Ready {
            id,
            job,
            recheck: closed,
            inspectable,
            ..
        } = row
        else {
            panic!("Unreadable record")
        };
        let n = (0..3)
            .find(|i| job.destination == root.join(format!("out-{i}")))
            .expect("Unexpected route");
        assert_eq!(job.algorithm, if n == 1 { "SHA-256" } else { "BLAKE3" });
        assert_eq!((closed, inspectable), (n != 2, n == 2));
        let c = Control::default();
        let before = fs::read(jobs.join(&id)).unwrap();
        if closed {
            recheck(&jobs, &id, &c).unwrap();
        } else {
            inspect_interrupted(&jobs, &id, &c).unwrap();
        }
        assert_eq!(fs::read(jobs.join(&id)).unwrap(), before);
        assert_eq!(c.complete.load(Relaxed), 1);
        assert_eq!(c.failed.load(Relaxed), 0);
        counts[n] += 1;
    }
    assert_eq!(counts, [1; 3]);
    assert!(!root.join("out-2/busy.bin").try_exists().unwrap());
    println!("Two completed records rechecked and one interrupted record inspected");
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let local = PathBuf::from("local").canonicalize().unwrap();
    match args.as_slice() {
        [action] if action == "seed" => seed(&local),
        [action, tag]
            if action == "audit"
                && tag
                    .strip_prefix("upgrade-")
                    .is_some_and(|s| s.len() >= 12 && s.bytes().all(|b| b.is_ascii_digit())) =>
        {
            let root = local.join(tag);
            assert_eq!(root.canonicalize().unwrap(), root);
            audit(&root)
        }
        _ => panic!("Expected seed or audit upgrade-TIMESTAMP"),
    }
}
