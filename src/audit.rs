//! Read-only checks for completed jobs and evidence from interrupted transfers.
use super::*;

fn inspect(
    path: &Path,
    len: u64,
    proof: &Proof,
    alg: &str,
    buf: &mut [u8],
    c: &Control,
    progress: Option<&AtomicU64>,
) -> io::Result<String> {
    let parent = path.parent().ok_or_else(|| issue("Invalid folder"))?;
    let _guard = guard_dir(parent)?;
    if resolve_existing(parent)? != parent {
        return Err(issue("Folder redirected since transfer"));
    }
    let mut file = open(path, false)?;
    if file.metadata()?.len() != len {
        return Err(issue("File size changed"));
    }
    let hash = pump(&mut file, None, buf, alg, c, progress, true)?;
    compare(&proof.hash, &hash)?;
    let actual = streams(path)?;
    if actual.len() != proof.streams.len() {
        return Err(issue("Named streams changed"));
    }
    for name in actual {
        let (_, expected) = proof
            .streams
            .iter()
            .find(|(n, _)| n == &name)
            .ok_or_else(|| issue("Unexpected named stream"))?;
        let mut stream = open(&stream_path(path, &name), false)?;
        compare(
            expected,
            &pump(&mut stream, None, buf, alg, c, None, false)?,
        )?;
    }
    Ok(hash)
}

type Check<'a> = (&'a Path, u64, &'a Proof, &'static str);

fn planned_checks<'a>(
    journal: &'a Journal,
    job: &Job,
    items: &'a [Item],
    root: &Path,
    c: &Control,
    inspecting: bool,
) -> io::Result<Vec<Check<'a>>> {
    let mut checks: Vec<Check<'a>> = vec![];
    for (i, item) in items.iter().enumerate() {
        c.checkpoint()?;
        let Some(state) = journal.states.get(&i) else {
            continue;
        };
        if !inspecting
            && !state.done
            && let Some((dst, retained)) = &state.published
        {
            if state.proof.is_none() || retained.is_none() {
                return Err(issue(format!(
                    "Resume blocked. Publication has no completed verification record. Review {} and {}.",
                    item.src.display(),
                    dst.display()
                )));
            }
            if !item.src.is_absolute() {
                return Err(issue("Invalid source in the saved move"));
            }
            match fs::symlink_metadata(&item.src) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(e) => return Err(e),
                Ok(_) => {
                    return Err(issue(format!(
                        "Resume blocked. A file still occupies the original path. Review {} and {}. No source was renamed.",
                        item.src.display(),
                        dst.display()
                    )));
                }
            }
        }
        // A crash between the two replacement renames can leave a backup
        // proof with no published destination. Inspection must never restore it.
        if inspecting && state.proof.is_none() {
            if let (Some(previous), Some((len, old))) = (&state.previous, &state.previous_proof) {
                sibling(previous, &item.dst, "-previous")?;
                if !previous.starts_with(root) {
                    return Err(issue("Invalid saved backup path"));
                }
                checks.push((previous, *len, old, "Recorded backup path"));
            }
            continue;
        }
        let Some(proof) = &state.proof else { continue };
        let (dst, retained) = match &state.published {
            Some((path, retained)) => (path, retained.as_ref()),
            None => (&item.dst, None),
        };
        if !dst.starts_with(root)
            || dst.parent() != item.dst.parent()
            || dst.file_name().is_none()
            || matches!(job.mode, Mode::Move) != retained.is_some()
        {
            return Err(issue("Invalid saved destination or recovery path"));
        }
        checks.push((dst, item.len, proof, "Destination"));
        if let (Some(previous), Some((len, old))) = (&state.previous, &state.previous_proof) {
            sibling(previous, &item.dst, "-previous")?;
            checks.push((previous, *len, old, "Previous version"));
        }
        if let Some(path) = retained {
            sibling(path, &item.src, "-moved")?;
            if !path.is_absolute() {
                return Err(issue("Invalid retained source"));
            }
            checks.push((path, item.len, proof, "Retained original"));
        }
    }

    Ok(checks)
}

pub(super) fn check_completed(
    journal: &Journal,
    job: &Job,
    items: &[Item],
    root: &Path,
    c: &Control,
) -> io::Result<()> {
    let checks = planned_checks(journal, job, items, root, c, false)?;
    if checks.is_empty() {
        return Ok(());
    }
    let mut buf = vec![0; 1 << 20];
    for (path, len, proof, label) in checks {
        c.checkpoint()?;
        c.phase(path, "Checking completed files");
        if let Err(err) = inspect(path, len, proof, &job.algorithm, &mut buf, c, None) {
            c.checkpoint()?;
            let detail = format!("{label} failed recheck at {}. {err}", path.display());
            c.record(Entry {
                source: path.to_owned(),
                target: PathBuf::new(),
                size: len,
                status: "Failed".into(),
                hash: String::new(),
                detail: detail.clone(),
            });
            return Err(issue(format!("Resume blocked. {detail}")));
        }
    }
    Ok(())
}

pub fn recheck(dir: &Path, id: &str, c: &Control) -> io::Result<Duration> {
    read_saved(dir, id, c, true, None)
}

/// Compare recorded checksums only. Never open the journal for append or
/// run recovery actions, even when an original still occupies its old path.
pub fn inspect_interrupted(dir: &Path, id: &str, c: &Control) -> io::Result<Duration> {
    read_saved(dir, id, c, false, None)
}

pub(super) fn read_saved(
    dir: &Path,
    id: &str,
    c: &Control,
    closed: bool,
    revision: Option<&str>,
) -> io::Result<Duration> {
    let start = Instant::now();
    validate_id(id)?;
    let (journal, Snapshot { job, items, root }) = Journal::load(&dir.join(id), false, closed)?;
    journal.check_revision(revision)?;
    // Resume enables BLAKE3 for remaining items if verification was initially off.
    let alg = if job.algorithm == "Off" {
        "BLAKE3"
    } else {
        &job.algorithm
    };
    if !NAMES.contains(&alg) || matches!(job.mode, Mode::Test) || !root.is_absolute() {
        return Err(issue("Invalid verification settings"));
    }
    let checks = planned_checks(&journal, &job, &items, &root, c, !closed)?;
    if checks.is_empty() {
        return Err(issue("No recorded checksums for this job"));
    }
    c.count.store(checks.len(), Relaxed);
    let total = checks
        .iter()
        .try_fold(0u64, |n, x| n.checked_add(x.1))
        .ok_or_else(|| issue("Invalid recorded size"))?;
    c.total.store(total, Relaxed);
    c.workers.store(1, Relaxed);
    let mut buf = vec![0; 1 << 20];
    for (path, len, proof, label) in checks {
        c.checkpoint()?;
        c.phase(
            path,
            if closed {
                "Rechecking"
            } else {
                "Inspecting saved checksums"
            },
        );
        let result = inspect(path, len, proof, alg, &mut buf, c, Some(&c.bytes));
        c.checkpoint()?;
        let (status, hash, detail) = match result {
            Ok(hash) => (
                "Matched",
                hash,
                format!("{label} matches the transfer record"),
            ),
            Err(err) => ("Failed", String::new(), format!("{label} · {err}")),
        };
        c.record(Entry {
            source: path.to_owned(),
            target: PathBuf::new(),
            size: len,
            status: status.into(),
            hash,
            detail,
        });
    }
    Ok(start.elapsed())
}

#[test]
fn previous_version_is_checked_independently_including_named_streams() {
    let dir = PathBuf::from("local").join(format!(
        "audit-backup-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let root = dir.join("dest");
    fs::create_dir(&root).unwrap();
    let dst = root.join("example.txt");
    let prior = unique(&dst, "previous");
    let src = dir.join("example.txt");
    let jobs = dir.join("jobs");
    File::create_new(&dst).unwrap().write_all(b"new").unwrap();
    File::create_new(&prior)
        .unwrap()
        .write_all(b"older")
        .unwrap();
    let ads = stream_path(&prior, ":note");
    File::create_new(&ads)
        .unwrap()
        .write_all(b"retained")
        .unwrap();
    let job = Job {
        sources: vec![src.clone()],
        destination: root.clone(),
        mode: Mode::Copy,
        conflict: Conflict::Replace,
        algorithm: "BLAKE3".into(),
        workers: 1,
        expected: String::new(),
    };
    let items = [Item {
        src,
        dst: dst.clone(),
        len: 3,
        modified: 0,
        approved: None,
        approved_id: None,
        source_version: None,
    }];
    let journal = Journal::start(&jobs, &job, &items, &root).unwrap();
    let proof = previous_proof(
        &prior,
        &mut open(&prior, true).unwrap(),
        "BLAKE3",
        &Control::default(),
        &mut [0; 4096],
    )
    .unwrap();
    assert_eq!(proof.hash, blake3::hash(b"older").to_hex().as_str());
    assert_eq!(proof.streams.len(), 1);
    journal
        .record(Event::Backup(0, prior.clone(), 5, proof), true)
        .unwrap();
    journal
        .record(Event::Published(0, dst.clone(), None), false)
        .unwrap();
    journal
        .record(
            Event::Checked(
                0,
                Proof {
                    hash: blake3::hash(b"new").to_hex().to_string(),
                    streams: vec![],
                },
            ),
            false,
        )
        .unwrap();
    journal.record(Event::Closed, true).unwrap();
    drop(journal);
    let rows = history(&jobs).unwrap();
    let id = rows[0].id();
    let ok = Control::default();
    recheck(&jobs, id, &ok).unwrap();
    assert_eq!(ok.complete.load(Relaxed), 2);
    assert_eq!(ok.bytes.load(Relaxed), 8);
    File::options()
        .append(true)
        .open(&ads)
        .unwrap()
        .write_all(b"!")
        .unwrap();
    let changed = Control::default();
    recheck(&jobs, id, &changed).unwrap();
    assert_eq!(changed.complete.load(Relaxed), 1);
    assert_eq!(changed.failed.load(Relaxed), 1);
    let log = changed.log.lock().unwrap();
    assert!(log[1].detail.contains("Previous version"));
    assert!(log[1].detail.contains("mismatch"));
    assert_eq!(fs::read(prior).unwrap(), b"older");
    assert_eq!(fs::read(dst).unwrap(), b"new");
}

#[test]
fn missing_move_destination_and_retained_source_are_reported_separately() {
    let dir = PathBuf::from("local").join(format!(
        "audit-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let root = dir.join("dest");
    fs::create_dir(&root).unwrap();
    let src = dir.join("sample.txt");
    let dst = root.join("sample.txt");
    let jobs = dir.join("jobs");
    let retained = unique(&src, "moved");
    let job = Job {
        sources: vec![src.clone()],
        destination: root.clone(),
        mode: Mode::Move,
        algorithm: "BLAKE3".into(),
        conflict: Conflict::Both,
        workers: 1,
        expected: String::new(),
    };
    let items = [Item {
        src,
        dst: dst.clone(),
        len: 4,
        modified: 0,
        approved: None,
        approved_id: None,
        source_version: None,
    }];
    // Model a completed move with missing files without removing anything.
    let journal = Journal::start(&jobs, &job, &items, &root).unwrap();
    let final_name = numbered(&dst, 2);
    journal
        .record(
            Event::Published(0, final_name.clone(), Some(retained.clone())),
            false,
        )
        .unwrap();
    journal
        .record(
            Event::Checked(
                0,
                Proof {
                    hash: blake3::hash(b"good").to_hex().to_string(),
                    streams: vec![],
                },
            ),
            false,
        )
        .unwrap();
    journal.record(Event::Closed, true).unwrap();
    drop(journal);
    let entries = history(&jobs).unwrap();
    let id = entries[0].id();
    let absent = Control::default();
    recheck(&jobs, id, &absent).unwrap();
    assert_eq!(absent.failed.load(Relaxed), 2);
    assert!(!retained.exists() && !final_name.exists());
    let mut writer = create(&final_name).unwrap();
    writer.write_all(b"oops").unwrap();
    assert!(check_publication(&dst, &writer, 4).is_err());
    check_publication(&final_name, &writer, 4).unwrap();
    drop(writer);
    File::create_new(&retained)
        .unwrap()
        .write_all(b"good")
        .unwrap();
    let retry = Control::default();
    recheck(&jobs, id, &retry).unwrap();
    assert_eq!(retry.failed.load(Relaxed), 1);
    assert_eq!(retry.complete.load(Relaxed), 1);
    let log = retry.log.lock().unwrap();
    assert!(log[0].detail.contains("mismatch"));
    assert_eq!(log[1].status, "Matched");
    assert_eq!(fs::read(&final_name).unwrap(), b"oops");
    assert_eq!(fs::read(&retained).unwrap(), b"good");
}
