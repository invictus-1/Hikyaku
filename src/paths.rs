//! Windows may allow normalized NT paths but deny the volume-to-letter lookup.
//! Keep the original drive letter for all I/O. Never open a device namespace path.
use super::{disk::Identity, *};
use std::path::{Component, Prefix};

const DRIVE_REMOVABLE: u32 = 2;

/// Resolve an existing transfer path, including on removable drives where
/// Windows cannot translate a normalized device path to a DOS drive name.
pub fn resolve_existing(path: &Path) -> io::Result<PathBuf> {
    match path.canonicalize() {
        Err(err) if err.kind() == io::ErrorKind::PermissionDenied => {
            let Some((root, absolute)) = drive_path(path) else {
                return Err(err);
            };
            if unsafe { GetDriveTypeW(wide(&root).as_ptr()) } != DRIVE_REMOVABLE {
                return Err(err);
            }
            anchored(&root, path, &absolute)
        }
        result => result,
    }
}

// Only accept fully qualified drive paths. Reject aliases, alternate streams,
// relative components, embedded NULs and ambiguous Win32 spelling.
fn drive_path(path: &Path) -> Option<(PathBuf, PathBuf)> {
    let mut components = path.components();
    let Component::Prefix(prefix) = components.next()? else {
        return None;
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return None;
    };
    if components.next()? != Component::RootDir {
        return None;
    }
    let root = PathBuf::from(format!("{}:\\", char::from(letter)));
    let mut absolute = PathBuf::from(format!("\\\\?\\{}:\\", char::from(letter)));
    for part in components {
        let Component::Normal(name) = part else {
            return None;
        };
        let text = name.to_str()?;
        if text.ends_with([' ', '.']) || text.contains([':', '/', '\0']) {
            return None;
        }
        absolute.push(name);
    }
    let input = path
        .to_str()?
        .strip_prefix("\\\\?\\")
        .unwrap_or(path.to_str()?);
    let output = absolute.to_str()?.strip_prefix("\\\\?\\")?;
    if !input.eq_ignore_ascii_case(output) {
        return None;
    }
    Some((root, absolute))
}

/// The path inside its drive as the file system knows it, after every redirection.
pub(super) fn plain_name(file: &File) -> io::Result<Vec<u16>> {
    final_name(file, VOLUME_NAME_NONE)
}

fn final_name(file: &File, flags: u32) -> io::Result<Vec<u16>> {
    let mut buf = vec![0; 512];
    loop {
        // Both volume formats use FILE_NAME_NORMALIZED (zero).
        let n = unsafe {
            GetFinalPathNameByHandleW(
                file.as_raw_handle(),
                buf.as_mut_ptr(),
                buf.len() as u32,
                flags,
            )
        } as usize;
        if n == 0 {
            return Err(io::Error::last_os_error());
        }
        if n < buf.len() {
            buf.truncate(n);
            return Ok(buf);
        }
        if n > 32768 || n == buf.len() {
            return Err(issue("Invalid normalized path length"));
        }
        buf.resize(n, 0);
    }
}

fn checked_name(root: &[u16], relative: &[u16], actual: &[u16]) -> io::Result<()> {
    let Some(device) = root.strip_suffix(&[b'\\' as u16]) else {
        return Err(issue("Invalid device root"));
    };
    if device.is_empty()
        || relative.first() != Some(&(b'\\' as u16))
        || actual.strip_prefix(device) != Some(relative)
    {
        return Err(issue(
            "Resolved path differs from the selected drive or folder",
        ));
    }
    Ok(())
}

fn attributes(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    plain(&file.metadata()?)?;
    Ok(file)
}

fn anchored(root: &Path, original: &Path, path: &Path) -> io::Result<PathBuf> {
    let anchor = guard_dir(root)?;
    let device = final_name(&anchor, VOLUME_NAME_NT)?;
    if final_name(&anchor, VOLUME_NAME_NONE)? != [b'\\' as u16] {
        return Err(issue("Expected a volume root"));
    }
    let serial = Identity::of(&anchor)?.volume;
    // Check every parent without following reparse points and keep them
    // open while validating the selected item and its reopened identity.
    let mut guards = Vec::new();
    let mut parents = path.ancestors().skip(1).collect::<Vec<_>>();
    while let Some(parent) = parents.pop() {
        guards.push(guard_dir(parent)?);
    }
    // Require access through the original spelling and prove that the
    // verbatim spelling used by transfer workers names the very same item.
    let selected = attributes(original)?;
    let relative = path.as_os_str().encode_wide().skip(6).collect::<Vec<_>>(); // strip \\?\X:
    checked_name(&device, &relative, &final_name(&selected, VOLUME_NAME_NT)?)?;
    let id = Identity::of(&selected)?;
    if id.file.is_none()
        || id.volume != serial
        || final_name(&selected, VOLUME_NAME_NONE)? != relative
    {
        return Err(issue("Removable volume or path mismatch"));
    }
    let reopened = attributes(path)?;
    if !Identity::of(&reopened)?.same_file(&id) {
        return Err(issue("Item changed while resolving its path"));
    }
    checked_name(&device, &relative, &final_name(&reopened, VOLUME_NAME_NT)?)?;
    Ok(path.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removable_paths_have_one_unambiguous_spelling() {
        for path in [
            "relative",
            "F:local",
            "F:\\..\\a",
            "F:\\a\\.\\b",
            "F:\\a:stream",
            "F:\\a. ",
            "\\\\server\\share\\t",
            "\\\\.\\F:\\a",
            "\\\\?\\GLOBALROOT\\Device\\x",
        ] {
            assert!(drive_path(Path::new(path)).is_none(), "{path}");
        }
        for path in ["F:\\test\\子", "\\\\?\\F:\\test\\子"] {
            let (root, abs) = drive_path(Path::new(path)).unwrap();
            assert_eq!(root, Path::new("F:\\"));
            assert_eq!(abs, Path::new("\\\\?\\F:\\test\\子"));
        }
    }

    #[test]
    fn volume_and_component_boundaries_are_exact() {
        let name = |s: &str| s.encode_utf16().collect::<Vec<_>>();
        let root = name("\\Device\\HarddiskVolume1\\");
        let tail = name("\\target");
        checked_name(&root, &tail, &name("\\Device\\HarddiskVolume1\\target")).unwrap();
        for wrong in [
            "\\Device\\HarddiskVolume11\\target",
            "\\Device\\HarddiskVolume1\\target2",
            "\\Device\\HarddiskVolume1\\redirect\\target",
        ] {
            assert!(checked_name(&root, &tail, &name(wrong)).is_err());
        }
    }

    #[test]
    fn handle_resolution_matches_windows_on_local_fixture() {
        for path in ["local", "Cargo.toml"] {
            let expected = Path::new(path).canonicalize().unwrap();
            let (root, full) = drive_path(&expected).unwrap();
            let original = std::env::current_dir().unwrap().join(path);
            assert_eq!(anchored(&root, &original, &full).unwrap(), expected);
        }
    }

    #[test]
    fn another_file_on_the_same_volume_is_rejected() {
        let selected = Path::new("Cargo.toml").canonicalize().unwrap();
        let different = Path::new("Cargo.lock").canonicalize().unwrap();
        let (root, full) = drive_path(&different).unwrap();
        assert!(anchored(&root, &selected, &full).is_err());
    }
}
