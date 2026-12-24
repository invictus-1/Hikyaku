//! GNU-style checksum lists. Resolve names only against the user's own scan.
use super::*;
use std::collections::BTreeMap;

const LIMIT: usize = 32 << 20;

fn key(name: &str) -> io::Result<String> {
    let name = name.replace('\\', "/");
    let name = name.strip_prefix("./").unwrap_or(&name);
    if name.contains(':')
        || name.chars().any(char::is_control)
        || name
            .split('/')
            .any(|s| s.is_empty() || s.ends_with(['.', ' ']))
    {
        return Err(issue("Expected a plain relative filename"));
    }
    Ok(name.to_owned())
}

fn parse(text: &str, width: usize) -> io::Result<BTreeMap<String, String>> {
    let mut entries = BTreeMap::new();
    let mut seen = HashSet::new();
    for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let invalid = || {
            told(fill(
                "Invalid checksum or relative filename on line {n}",
                &[("n", &(i + 1))],
            ))
        };
        let hash = line.get(..width).ok_or_else(invalid)?;
        if !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(invalid());
        }
        let rest = &line[width..];
        let name = rest
            .strip_prefix("  ")
            .or_else(|| rest.strip_prefix(" *"))
            .ok_or_else(invalid)?;
        let name = key(name).map_err(|_| invalid())?;
        if !seen.insert(name.to_uppercase()) {
            return Err(told(fill(
                "Duplicate filename on line {n}",
                &[("n", &(i + 1))],
            )));
        }
        entries.insert(name, hash.to_owned());
    }
    if entries.is_empty() {
        return Err(issue("The checksum list is empty"));
    }
    Ok(entries)
}

fn relative(path: &Path, base: &Path) -> io::Result<String> {
    let relative = path
        .strip_prefix(base)
        .map_err(|_| issue("Choose files in one folder to save a checksum list"))?;
    key(relative
        .to_str()
        .ok_or_else(|| issue("Expected a UTF-8 filename"))?)
}

pub fn verify_manifest(job: &Job, c: &Control, list: &Path) -> io::Result<Duration> {
    let started = Instant::now();
    if !(job.mode == Mode::Test)
        || job.sources.len() != 1
        || !job.expected.is_empty()
        || !NAMES.contains(&job.algorithm.as_str())
    {
        return Err(issue(
            "Choose one folder, a checksum list and the matching algorithm in Test",
        ));
    }
    let file = open(list, false)?;
    let mut text = String::new();
    file.take((LIMIT + 1) as u64).read_to_string(&mut text)?;
    if text.len() > LIMIT {
        return Err(issue("Checksum lists can be up to 32 MiB"));
    }
    let mut wanted = parse(&text, hasher(&job.algorithm, false).finish().len())?;
    let root = &job.sources[0];
    let _root = guard_dir(root)?;
    let base = resolve_existing(root)?;
    let mut plan = Plan::new(c, PathBuf::new());
    c.phase(&base, tr("Looking for listed files"));
    // Do not open paths supplied by a manifest, including device names, shares,
    // alternate streams and parent components. Only hash enumerated regular files.
    plan.walk(base.clone(), PathBuf::new())?;
    let mut items = Vec::with_capacity(wanted.len());
    let mut bytes = 0;
    // Only listed names matter: a link elsewhere in the folder is no reason to stop.
    let problems = plan
        .problems
        .iter()
        .filter_map(|p| Some((relative(&p.src, &base).ok()?, p.why.clone())))
        .collect::<Vec<_>>();
    for mut item in plan.items {
        c.checkpoint()?;
        if let Some(hash) = wanted.remove(&relative(&item.src, &base)?) {
            bytes += item.len;
            item.proof = Some(Proof {
                hash,
                streams: vec![],
            });
            items.push((items.len(), item));
        }
    }
    c.total.store(bytes, Relaxed);
    c.count.store(items.len() + wanted.len(), Relaxed);
    for (name, _) in wanted {
        c.checkpoint()?;
        // A folder that can't be read hides everything below it.
        let why = problems.iter().find(|(p, _)| {
            name.strip_prefix(p.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        });
        c.record(Entry {
            source: name.into(),
            target: PathBuf::new(),
            size: 0,
            status: "Failed".into(),
            detail: why.map_or_else(
                || tr("Listed file missing. Check the selected folder and filename case.").into(),
                |(_, why)| why.clone(),
            ),
            hash: String::new(),
        });
    }
    dispatch(
        &Ctx::new(job, c, None, PathBuf::new(), String::new())?,
        &items,
    )?;
    if c.failed.load(Relaxed) == 0 {
        *c.export.lock().unwrap() = Some((base, job.algorithm.clone()));
    }
    Ok(started.elapsed())
}

impl Control {
    pub fn can_export(&self) -> bool {
        self.export.lock().unwrap().is_some()
    }
}

pub fn export_manifest(c: &Control, destination: &Path) -> io::Result<()> {
    let (base, algorithm) = c
        .export
        .lock()
        .unwrap()
        .clone()
        .ok_or_else(|| issue("Finish a verified transfer or test first"))?;
    let width = hasher(&algorithm, false).finish().len();
    let mut entries = BTreeMap::new();
    let mut seen = HashSet::new();
    let mut length = 0;
    for e in c.log.lock().unwrap().iter() {
        let path = match e.status.as_str() {
            "Hashed" | "Matched" => &e.source,
            "Verified" | "Moved" => &e.target,
            _ => return Err(issue("Cannot export an incomplete transfer")),
        };
        let name = relative(path, &base)?;
        if e.hash.len() != width
            || !e.hash.bytes().all(|b| b.is_ascii_hexdigit())
            || !seen.insert(name.to_uppercase())
        {
            return Err(issue("Missing checksum or ambiguous filename"));
        }
        length += name.len() + width + 3;
        if length > LIMIT {
            return Err(issue("Checksum list exceeds 32 MiB"));
        }
        entries.insert(name, e.hash.clone());
    }
    if entries.is_empty() {
        return Err(issue("No checksums to save"));
    }
    let mut data = Vec::with_capacity(length);
    for (name, hash) in entries {
        writeln!(data, "{hash} *{name}")?;
    }
    if destination.file_name().is_none() || destination.try_exists()? {
        return Err(issue("Choose a new filename for the checksum list"));
    }
    let part = unique(destination, "partial");
    let mut out = OpenOptions::new()
        .access_mode(0xC000_0000 | DELETE)
        .write(true)
        .share_mode(FILE_SHARE_READ)
        .create_new(true)
        .open(&part)?;
    out.write_all(&data)
        .and_then(|_| out.sync_all())
        .and_then(|_| rename(&out, destination))
        .map_err(|e| {
            let _ = remove(&out);
            told(explain(&e))
        })
}
