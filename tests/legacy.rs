//! Original 0.2 journal wire format, independent of the current event serializer.
use hikyaku::transfer::*;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    os::windows::fs::MetadataExt,
    path::PathBuf,
    sync::atomic::Ordering::Relaxed,
    time::{SystemTime, UNIX_EPOCH},
};

const ID: &str = "123-4.job";

fn record(file: &mut fs::File, value: Value) {
    let line = value.to_string();
    writeln!(file, "{line}\t{}", blake3::hash(line.as_bytes()).to_hex()).unwrap();
}

fn fixture(published: bool, closed: bool) -> PathBuf {
    let dir = PathBuf::from("local").join(format!(
        "legacy-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let src = dir.join("old.txt");
    let root = dir.join("dest");
    let dst = root.join("old.txt");
    fs::create_dir(&root).unwrap();
    fs::File::create_new(&src)
        .unwrap()
        .write_all(b"old")
        .unwrap();
    let mut file = fs::File::create_new(dir.join(ID)).unwrap();
    record(
        &mut file,
        json!({
            "root":root,
            "job":{"sources":[src],"destination":root,"mode":"copy","conflict":"skip","algorithm":"BLAKE3","workers":1,"expected":""},
            "items":[{"src":src,"dst":dst,"len":3,"modified":src.metadata().unwrap().last_write_time(),"approved":null}]
        }),
    );
    if published {
        fs::File::create_new(&dst)
            .unwrap()
            .write_all(b"old")
            .unwrap();
        record(&mut file, json!({"Published":[0,dst,null]}));
    }
    if closed {
        record(&mut file, json!({"Finished":0}));
        record(&mut file, json!("Closed"));
    }
    dir
}

#[test]
fn resume_old_plan_and_recheck_the_new_copy() {
    let dir = fixture(false, false);
    let old = fs::read(dir.join(ID)).unwrap();
    assert!(matches!(
        &history(&dir).unwrap()[..],
        [Pending::Ready { recheck: false, .. }]
    ));
    let c = Control::default();
    resume(&dir, ID, &c).unwrap();
    assert_eq!(c.complete.load(Relaxed), 1);
    assert!(fs::read(dir.join(ID)).unwrap().starts_with(&old));
    let audit = Control::default();
    recheck(&dir, ID, &audit).unwrap();
    assert_eq!(audit.complete.load(Relaxed), 1);
    assert_eq!(fs::read(dir.join("old.txt")).unwrap(), b"old");
    assert_eq!(fs::read(dir.join("dest/old.txt")).unwrap(), b"old");
}

#[test]
fn old_publications_without_digests_are_never_verified_by_assumption() {
    for closed in [false, true] {
        let dir = fixture(true, closed);
        let old = fs::read(dir.join(ID)).unwrap();
        assert_eq!(history(&dir).unwrap().is_empty(), closed);
        assert!(resume(&dir, ID, &Control::default()).is_err());
        assert!(recheck(&dir, ID, &Control::default()).is_err());
        assert_eq!(fs::read(dir.join(ID)).unwrap(), old);
        assert_eq!(fs::read(dir.join("old.txt")).unwrap(), b"old");
        assert_eq!(fs::read(dir.join("dest/old.txt")).unwrap(), b"old");
    }
}

#[test]
fn incomplete_legacy_records_block_the_whole_batch_before_dispatch() {
    for kind in ["swap", "review", "move"] {
        let dir = PathBuf::from("local").join(format!(
            "legacy-{}-{}-{}",
            kind,
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let root = dir.join("out");
        fs::create_dir(&root).unwrap();
        let first = dir.join("first.txt");
        let last = dir.join("last.txt");
        let backup = root.join("last.txt.hikyaku-abc-1-previous");
        let write = |path: &PathBuf, data: &[u8]| {
            fs::File::create_new(path).unwrap().write_all(data).unwrap();
        };
        write(&first, b"one");
        write(&last, b"two");
        write(&backup, b"unknown");
        let item = |src: &PathBuf| {
            json!({
                "src":src, "dst":root.join(src.file_name().unwrap()), "len":3,
                "modified":src.metadata().unwrap().last_write_time(), "approved":null
            })
        };
        let mut second = item(&last);
        if kind == "review" {
            second["approved"] = json!([7, 123]);
        }
        let mode = if kind == "move" { "move" } else { "copy" };
        let mut file = fs::File::create_new(dir.join(ID)).unwrap();
        record(
            &mut file,
            json!({
                "root":root,
                "job":{"sources":[first,last],"destination":root,"mode":mode,"conflict":"newer",
                       "algorithm":"BLAKE3","workers":1,"expected":""},
                "items":[item(&first),second]
            }),
        );
        if kind == "swap" {
            record(&mut file, json!({"Swap":[1,backup]}));
        }
        drop(file);
        let before = fs::read(dir.join(ID)).unwrap();
        let reason = if kind == "swap" {
            "No saved checksum"
        } else {
            "No saved source identity"
        };
        assert!(matches!(
            &history(&dir).unwrap()[..],
            [Pending::Unavailable {problem, ..}] if problem.contains(reason)
        ));
        let c = Control::default();
        assert!(
            resume(&dir, ID, &c)
                .unwrap_err()
                .to_string()
                .contains(reason)
        );
        assert_eq!(c.bytes.load(Relaxed), 0);
        assert_eq!(c.count.load(Relaxed), 0);
        assert_eq!(fs::read(dir.join(ID)).unwrap(), before);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        assert_eq!(fs::read(backup).unwrap(), b"unknown");
        assert_eq!(fs::read(first).unwrap(), b"one");
        assert_eq!(fs::read(last).unwrap(), b"two");
    }
}
