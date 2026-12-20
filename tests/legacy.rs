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
