//! The end of a transfer: folder dates, and the originals of a move.
//!
//! An original only goes when its copy was read back from the drive, its record
//! is saved, and the original itself is still exactly the file that was copied.
use super::{disk::*, engine::Original, *};
use std::collections::HashMap;

unsafe extern "C" {
    fn recycle(paths: *const *const u16, count: u32) -> i32;
}

/// Finished copies of an interrupted move, read again before their originals go.
pub(super) fn recheck_moves(ctx: &Ctx, again: Vec<(usize, Item, Done, PathBuf)>) -> io::Result<()> {
    if again.is_empty() {
        return Ok(());
    }
    let mut job = ctx.job.clone();
    job.mode = Mode::Test;
    job.expected = String::new();
    let quiet = Control::default();
    let check = Ctx::new(&job, &quiet, None, PathBuf::new(), String::new())?;
    for part in again.chunks(256) {
        ctx.c.checkpoint()?;
        ctx.c
            .phase(&part[0].3, tr("Reading finished copies again"));
        let items = part
            .iter()
            .enumerate()
            .map(|(n, (_, _, done, target))| {
                let item = Item {
                    src: target.clone(),
                    rel: PathBuf::new(),
                    len: done.size,
                    approved: None,
                    proof: Some(done.proof.clone()),
                };
                (n, item)
            })
            .collect::<Vec<_>>();
        dispatch(&check, &items)?;
        let results = std::mem::take(&mut *quiet.log.lock().unwrap())
            .into_iter()
            .map(|e| (e.source.clone(), e))
            .collect::<HashMap<_, _>>();
        for (index, item, done, target) in part {
            let good = results.get(target).is_some_and(|e| e.status == "Matched");
            ctx.c.bytes.fetch_add(item.len, Relaxed);
            ctx.c.checked.fetch_add(item.len, Relaxed);
            ctx.c.reused.fetch_add(item.len, Relaxed);
            let version = File::options()
                .access_mode(FILE_READ_ATTRIBUTES)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
                .open(&item.src)
                .and_then(|f| Version::of(&f));
            let status = match (good, version) {
                (true, Ok(version)) => {
                    // Only if the original is still what was copied.
                    let same = version.size == done.size && same_content(ctx, item, done);
                    if same {
                        ctx.done.lock().unwrap().push(Original {
                            index: *index,
                            path: item.src.clone(),
                            version,
                            incomplete: false,
                        });
                    }
                    "Verified"
                }
                _ => "Failed",
            };
            ctx.c.record(Entry {
                source: item.src.clone(),
                target: target.clone(),
                size: done.size,
                status: status.into(),
                hash: done.proof.hash.clone(),
                detail: if status == "Failed" {
                    tr("The copy no longer matches its checksum. The original was kept").into()
                } else {
                    tr("Finished before the interruption and checked again").into()
                },
            });
        }
    }
    Ok(())
}
fn same_content(ctx: &Ctx, item: &Item, done: &Done) -> bool {
    let mut job = ctx.job.clone();
    job.mode = Mode::Test;
    job.expected = String::new();
    let quiet = Control::default();
    let Ok(check) = Ctx::new(&job, &quiet, None, PathBuf::new(), String::new()) else {
        return false;
    };
    let mut item = item.clone();
    item.len = done.size;
    item.proof = Some(done.proof.clone());
    dispatch(&check, &[(0, item)]).is_ok() && quiet.complete.load(Relaxed) == 1
}

/// Everything after the last file.
pub(super) fn finish(ctx: &Ctx, folders: &[Folder], sources: &[PathBuf]) -> io::Result<()> {
    let c = ctx.c;
    c.checkpoint_final()?;
    // The deepest first. Making a file changes the date of its folder.
    for f in folders.iter().rev().filter(|f| f.new) {
        let _ = f.basic.apply_folder(&ctx.root.join(&f.rel));
    }
    if let Some(j) = ctx.journal {
        j.sync()?;
    }
    if ctx.job.mode == Mode::Move {
        farewell(ctx, folders, sources)?;
    }
    if c.failed.load(Relaxed) == 0
        && let Some(j) = ctx.journal
    {
        j.record(&Line::Closed, true)?;
    }
    Ok(())
}

fn unchanged(o: &Original) -> bool {
    OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&o.path)
        .and_then(|f| Version::of(&f))
        .is_ok_and(|v| v == o.version)
}
/// Whether a folder holds nothing but files whose copies are proven.
fn only_proven(folder: &Path, proven: &HashSet<&Path>) -> io::Result<bool> {
    let mut pending = vec![folder.to_owned()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let m = entry.metadata()?;
            if plain(&m).is_err() {
                return Ok(false);
            }
            if m.is_dir() {
                pending.push(entry.path());
            } else if !proven.contains(entry.path().as_path()) {
                return Ok(false);
            }
        }
    }
    Ok(true)
}
fn to_bin(paths: &[&Path]) {
    for part in paths.chunks(500) {
        // Explorer's own functions take ordinary paths.
        let names = part
            .iter()
            .map(|p| shown(p).encode_utf16().chain([0]).collect::<Vec<_>>())
            .collect::<Vec<_>>();
        let list = names.iter().map(|n| n.as_ptr()).collect::<Vec<_>>();
        // The result isn't needed: what is still there wasn't taken.
        // SAFETY: `count` pointers to zero-terminated names that outlive the call.
        unsafe { recycle(list.as_ptr(), list.len() as u32) };
    }
}
fn farewell(ctx: &Ctx, folders: &[Folder], sources: &[PathBuf]) -> io::Result<()> {
    let c = ctx.c;
    let mut done = std::mem::take(&mut *ctx.done.lock().unwrap());
    let mut result = Farewell::default();
    if ctx.job.originals == Originals::Keep {
        // Empty folders are originals, too.
        if done.is_empty() {
            return Ok(());
        }
        result.kept = done.len();
        result.why = tr("The originals were kept, as chosen.").into();
        *c.farewell.lock().unwrap() = Some(result);
        return Ok(());
    }
    if done.is_empty() {
        clear_folders(folders);
        return Ok(());
    }
    c.phase(
        &done[0].path,
        if ctx.job.originals == Originals::Bin {
            tr("Putting the originals in the Recycle Bin")
        } else {
            tr("Removing the originals")
        },
    );
    let all = done.len();
    done.retain(|o| !o.incomplete);
    let lossy = all - done.len();
    done.retain(unchanged);
    let changed = all - lossy - done.len();
    c.checkpoint_final()?;
    if ctx.job.originals == Originals::Bin {
        let proven = done
            .iter()
            .map(|o| o.path.as_path())
            .collect::<HashSet<_>>();
        // A folder that was moved completely goes as one.
        let mut together = vec![];
        for s in sources {
            if let Ok(s) = resolve_existing(s)
                && s.is_dir()
                && folders.iter().any(|f| f.src == s)
                && only_proven(&s, &proven).unwrap_or(false)
            {
                together.push(s);
            }
        }
        to_bin(&together.iter().map(PathBuf::as_path).collect::<Vec<_>>());
        let single = done
            .iter()
            .map(|o| o.path.as_path())
            .filter(|p| fs::exists(p).unwrap_or(true))
            .collect::<Vec<_>>();
        if c.checkpoint().is_ok() {
            to_bin(&single);
        }
    } else {
        for o in &done {
            if c.checkpoint().is_err() {
                break;
            }
            // Looked at and removed through one handle, so that it is the same file.
            let _ = open(&o.path, true).and_then(|f| {
                if Version::of(&f)? != o.version {
                    return Err(told("Changed"));
                }
                remove(&f)
            });
        }
    }
    let mut left = HashMap::new();
    for o in &done {
        if fs::exists(&o.path).unwrap_or(true) {
            left.insert(o.index, ());
        }
    }
    clear_folders(folders);
    result.gone = done.len() - left.len();
    result.kept = all - result.gone;
    let mut why = vec![];
    if !left.is_empty() {
        why.push(if ctx.job.originals == Originals::Bin {
            tr("Their drive has no Recycle Bin, or they don't fit in it. They were kept.")
        } else {
            tr("Windows didn't let some of them go. They were kept.")
        });
    }
    if changed > 0 {
        why.push(tr("Some changed after they were copied. They were kept."));
    }
    if lossy > 0 {
        why.push(tr("Some hold extra data the new drive can't hold. They were kept."));
    }
    result.why = sentences(&why);
    // The report calls moved what is really gone.
    let gone = done
        .iter()
        .filter(|o| !left.contains_key(&o.index))
        .map(|o| o.path.as_path())
        .collect::<HashSet<_>>();
    for e in c.log.lock().unwrap().iter_mut() {
        if e.status == "Verified" {
            if gone.contains(e.source.as_path()) {
                e.status = "Moved".into();
            } else {
                also(&mut e.detail, tr("The original was kept."));
            }
        }
    }
    *c.farewell.lock().unwrap() = Some(result);
    c.checkpoint_final()
}
/// Removes the source's folders that are empty now. Windows refuses all others.
fn clear_folders(folders: &[Folder]) {
    for f in folders.iter().rev() {
        let _ = fs::remove_dir(&f.src);
    }
}
