use hikyaku::transfer::*;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::Ordering::Relaxed,
    time::{SystemTime, UNIX_EPOCH},
};

fn write(path: &Path, bytes: &[u8]) {
    fs::File::create_new(path)
        .unwrap()
        .write_all(bytes)
        .unwrap();
}
fn setup() -> (PathBuf, Job) {
    let root = PathBuf::from("local").join(format!(
        "manifest-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all("local").unwrap();
    fs::create_dir(&root).unwrap();
    let base = root.join("input");
    fs::create_dir_all(base.join("nested")).unwrap();
    write(&base.join("nested/飛 脚.txt"), b"abc");
    write(&base.join("empty.bin"), b"");
    let job = Job {
        sources: vec![base],
        destination: root.join("out"),
        mode: Mode::Test,
        conflict: Conflict::Skip,
        algorithm: "SHA-256".into(),
        workers: 2,
        expected: String::new(),
        originals: Default::default(),
    };
    (root, job)
}
const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

#[test]
fn portable_round_trip_and_no_overwrite() {
    let (root, job) = setup();
    let list = root.join("checksums.sha256");
    let c = Control::default();
    run(&job, &c).unwrap();
    export_manifest(&c, &list).unwrap();
    let data = fs::read_to_string(&list).unwrap();
    assert!(data.contains(&format!("{ABC} *nested/飛 脚.txt\n")));
    assert!(!data.contains("local"));
    assert!(export_manifest(&c, &list).is_err());
    assert_eq!(fs::read_to_string(&list).unwrap(), data);
    let c = Control::default();
    verify_manifest(&job, &c, &list).unwrap();
    assert_eq!(c.complete.load(Relaxed), 2);
    assert!(c.log.lock().unwrap().iter().all(|e| e.status == "Matched"));
    assert_eq!(c.bytes.load(Relaxed), 3);
}

#[test]
fn matches_only_listed_files_and_reports_missing_and_mismatched() {
    let (root, job) = setup();
    let list = root.join("import.sha256");
    write(&list, format!("\u{feff}# sample\r\n{}  ./nested\\飛 脚.txt\r\n{ABC} *empty.bin\r\n{ABC} *missing.bin\r\n",ABC.to_uppercase()).as_bytes());
    let c = Control::default();
    verify_manifest(&job, &c, &list).unwrap();
    assert_eq!(c.complete.load(Relaxed), 1);
    assert_eq!(c.failed.load(Relaxed), 2);
    assert_eq!(c.count.load(Relaxed), 3);
    assert!(!c.can_export());
    assert!(
        c.log
            .lock()
            .unwrap()
            .iter()
            .any(|e| e.detail.contains("doesn't match"))
    );
    assert!(!job.sources[0].join("missing.bin").exists());
    assert!(!job.destination.exists());
}

#[test]
fn malformed_or_ambiguous_names_fail_before_hashing() {
    let (root, job) = setup();
    for (i, name) in [
        "../secret",
        "sub/../../outside",
        "C:\\test",
        "\\\\host\\file",
        "/file",
        "a:b",
        "a//b",
        "a.",
        "foo/./a",
        "empty.bin\nbad",
        "foo\n",
        "",
    ]
    .iter()
    .enumerate()
    {
        let path = root.join(format!("list-{i}"));
        let row = if *name == "foo\n" {
            format!("{ABC} *Foo\n{ABC} *foo")
        } else {
            format!("{ABC} *{name}")
        };
        write(&path, row.as_bytes());
        let c = Control::default();
        assert!(verify_manifest(&job, &c, &path).is_err(), "{name}");
        assert_eq!(c.count.load(Relaxed), 0);
    }
}

#[test]
fn verified_copy_exports_relative_to_destination() {
    let (root, mut job) = setup();
    job.mode = Mode::Copy;
    fs::create_dir(&job.destination).unwrap();
    let c = Control::default();
    run(&job, &c).unwrap();
    let list = root.join("copied.sha256");
    export_manifest(&c, &list).unwrap();
    assert!(
        fs::read_to_string(&list)
            .unwrap()
            .contains(" *input/nested/飛 脚.txt")
    );
    assert!(verify_manifest(&job, &Control::default(), &list).is_err());
    job.mode = Mode::Test;
    job.sources = vec![job.destination.clone()];
    let v = Control::default();
    verify_manifest(&job, &v, &list).unwrap();
    assert_eq!(v.complete.load(Relaxed), 2);
    assert_eq!(v.failed.load(Relaxed), 0);
}
