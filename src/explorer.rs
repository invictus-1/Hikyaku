//! Hikyaku in Explorer: the question "Windows or Hikyaku?" when files are pasted,
//! and entries in the right-click menu. Off until the person switches it on, only
//! for this Windows account. Switching it on writes one small file beside
//! Hikyaku.exe (`explorer/lib.rs`, which says how it works) and tells Windows about
//! it. Switching it off takes all of that away again.
use hikyaku::words::{key, tr, tr_for};
use std::{
    ffi::OsString,
    fs, io,
    os::windows::{ffi::OsStringExt, fs::MetadataExt},
    path::{Path, PathBuf},
};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

include!("../explorer/shared.rs");
const PART: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/Hikyaku-Explorer.dll"));
const NAME: &str = "Hikyaku-Explorer.dll";
/// A former one, in use by Explorer until it closes.
const OLD: &str = "Hikyaku-Explorer-old-";
const LINK: u32 = 0x400;
const PASTE_AT: [&str; 2] = [
    r"Directory\shellex\DragDropHandlers",
    r"Drive\shellex\DragDropHandlers",
];
const MENU_AT: [&str; 3] = [
    r"*\shellex\ContextMenuHandlers",
    r"Directory\shellex\ContextMenuHandlers",
    r"Directory\Background\shellex\ContextMenuHandlers",
];

/// Where it goes. A test has places of its own.
#[derive(Clone, Debug)]
pub struct Place {
    /// Hikyaku.exe, and beside it the part for Explorer.
    pub exe: PathBuf,
    /// Under HKEY_CURRENT_USER.
    pub classes: String,
    pub key: String,
    /// Where Windows notes which helpers it has loaded.
    pub noted: String,
}
/// What pasting does: "windows" (off), "ask" or "hikyaku". And whether the
/// right-click menu has entries.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub way: String,
    pub menu: bool,
}
impl Choice {
    pub fn new(way: &str, menu: bool) -> Self {
        let known = matches!(way, "ask" | "hikyaku");
        Self {
            way: if known { way } else { "windows" }.into(),
            menu,
        }
    }
    pub fn off() -> Self {
        Self::new("windows", false)
    }
}
fn person() -> RegKey {
    RegKey::predef(HKEY_CURRENT_USER)
}
fn absent(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        done => done,
    }
}
impl Place {
    pub fn new(exe: PathBuf) -> Self {
        Self {
            exe,
            classes: r"Software\Classes".into(),
            key: KEY.into(),
            noted: r"Software\Microsoft\Windows\CurrentVersion\Shell Extensions\Cached".into(),
        }
    }
    fn folder(&self) -> &Path {
        self.exe.parent().unwrap_or(Path::new(""))
    }
    pub fn part(&self) -> PathBuf {
        self.folder().join(NAME)
    }
    pub fn now(&self) -> Choice {
        person()
            .open_subkey(&self.key)
            .map_or(Choice::off(), |key| {
                let get = |name: &str| key.get_value::<String, _>(name).unwrap_or_default();
                Choice::new(&get("Way"), get("Menu") == "1")
            })
    }
    /// Whether anything of it is there.
    fn is_there(&self) -> bool {
        person().open_subkey(&self.key).is_ok() || self.part().exists()
    }
    /// Does what was chosen, all of it or nothing.
    pub fn set(&self, choice: &Choice) -> io::Result<()> {
        if *choice == Choice::off() {
            return self.off();
        }
        // Nothing new for Explorer: then it isn't told, because it draws all its icons again.
        let same = self.now() == *choice && fs::read(self.part()).is_ok_and(|there| there == PART);
        let done = self.write_part().and_then(|()| self.register(choice));
        if done.is_err() {
            let _ = self.off();
        }
        if !same {
            tell_windows();
        }
        done
    }
    /// After an update, or in another language: the same again. "Always Windows",
    /// ticked in the question, needs nothing in Explorer any more.
    pub fn refresh(&self) -> io::Result<()> {
        if self.is_there() {
            self.set(&self.now())
        } else {
            Ok(())
        }
    }
    fn write_part(&self) -> io::Result<()> {
        self.sweep();
        let to = self.part();
        if fs::symlink_metadata(&to).is_ok_and(|m| m.file_attributes() & LINK != 0) {
            return Err(io::Error::from(io::ErrorKind::AlreadyExists));
        }
        if fs::read(&to).is_ok_and(|there| there == PART) {
            return Ok(());
        }
        self.put_aside(None)?;
        fs::write(&to, PART)?;
        if fs::read(&to)? != PART {
            return Err(io::Error::other(tr("The copy doesn't match.")));
        }
        Ok(())
    }
    fn register(&self, choice: &Choice) -> io::Result<()> {
        // First what it needs, last what makes Explorer ask it.
        let (own, _) = person().create_subkey(&self.key)?;
        let language = crate::chosen_language();
        for (name, text) in TEXTS {
            own.set_value(name, &tr_for(&language, text))?;
        }
        own.set_value("Program", &self.exe.as_os_str())?;
        own.set_value("Way", &choice.way)?;
        own.set_value("Menu", &if choice.menu { "1" } else { "0" })?;
        for (id, places, wanted) in [
            (DROP_ID, &PASTE_AT[..], choice.way != "windows"),
            (MENU_ID, &MENU_AT[..], choice.menu),
        ] {
            if !wanted {
                self.unregister(id, places)?;
                continue;
            }
            let (class, _) = person().create_subkey(format!(r"{}\CLSID\{id}", self.classes))?;
            class.set_value("", &"Hikyaku")?;
            let (server, _) = class.create_subkey("InprocServer32")?;
            server.set_value("", &self.part().as_os_str())?;
            server.set_value("ThreadingModel", &"Apartment")?;
            for at in places {
                let entry = format!(r"{}\{at}\Hikyaku", self.classes);
                person().create_subkey(entry)?.0.set_value("", &id)?;
            }
        }
        Ok(())
    }
    fn unregister(&self, id: &str, places: &[&str]) -> io::Result<()> {
        for at in places {
            let entry = format!(r"{}\{at}\Hikyaku", self.classes);
            // Only ours: the name is there for everybody.
            let ours = person()
                .open_subkey(&entry)
                .and_then(|k| k.get_value::<String, _>(""))
                .is_ok_and(|v| v == id);
            if ours {
                absent(person().delete_subkey_all(&entry))?;
            }
            // The keys above it, if nothing else is in them.
            let mut above = format!(r"{}\{at}", self.classes);
            while above.len() > self.classes.len() {
                let empty = person()
                    .open_subkey(&above)
                    .and_then(|k| k.query_info())
                    .is_ok_and(|i| i.sub_keys == 0 && i.values == 0);
                if !empty || person().delete_subkey(&above).is_err() {
                    break;
                }
                above.truncate(above.rfind('\\').unwrap_or(0));
            }
        }
        absent(person().delete_subkey_all(format!(r"{}\CLSID\{id}", self.classes)))
    }
    /// Takes every trace away.
    pub fn off(&self) -> io::Result<()> {
        let was = self.is_there();
        let done = self
            .unregister(DROP_ID, &PASTE_AT)
            .and(self.unregister(MENU_ID, &MENU_AT))
            .and(absent(person().delete_subkey_all(&self.key)));
        if was {
            tell_windows();
            self.forget_notes();
        }
        self.sweep();
        done.and(self.put_aside(Some(std::env::temp_dir())))
    }
    /// Windows' notes about our two, and no others.
    fn forget_notes(&self) {
        use winreg::enums::{KEY_READ, KEY_SET_VALUE};
        let notes = person().open_subkey_with_flags(&self.noted, KEY_READ | KEY_SET_VALUE);
        if let Ok(notes) = notes {
            let names: Vec<String> = notes.enum_values().flatten().map(|v| v.0).collect();
            for name in names {
                if name.starts_with(DROP_ID) || name.starts_with(MENU_ID) {
                    let _ = notes.delete_value(name);
                }
            }
        }
    }
    /// Explorer may have the file loaded. Then it can't be deleted, but it can get
    /// another name: in `to`, or beside itself.
    fn put_aside(&self, to: Option<PathBuf>) -> io::Result<()> {
        let part = self.part();
        if absent(fs::remove_file(&part)).is_ok() {
            return Ok(());
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let name = format!("{OLD}{stamp}.tmp");
        // The folder for temporary files can be on another drive.
        to.map_or(Err(io::Error::from(io::ErrorKind::NotFound)), |to| {
            fs::rename(&part, to.join(&name))
        })
        .or_else(|_| fs::rename(&part, self.folder().join(&name)))
    }
    /// Former ones that Explorer has let go of.
    fn sweep(&self) {
        for folder in [self.folder(), &std::env::temp_dir()] {
            for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with(OLD) && name.ends_with(".tmp") {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
    }
}
/// Explorer reads the list of its helpers again.
fn tell_windows() {
    use windows_sys::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
    if !cfg!(test) {
        let none = std::ptr::null();
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, none, none) };
    }
}

/// What Explorer sent: files for a folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub what: String,
    pub target: PathBuf,
    pub files: Vec<PathBuf>,
}
fn requests(home: &Path) -> PathBuf {
    home.join("Requests")
}
/// Reads a request and removes it, so that it's only ever done once. Only one from
/// our own folder.
pub fn take(home: &Path, file: &Path) -> Option<Request> {
    let folder = requests(home);
    let plain =
        |p: &Path| fs::symlink_metadata(p).is_ok_and(|m| m.file_attributes() & LINK == 0);
    let own = file.parent() == Some(&folder) && file.extension().is_some_and(|x| x == "request");
    if !own || !plain(&folder) || !plain(file) || fs::metadata(file).ok()?.len() > 200 << 20 {
        return None;
    }
    let bytes = fs::read(file).ok()?;
    // Not removed, not done: it could come a second time.
    fs::remove_file(file).ok()?;
    let _ = fs::remove_dir(folder);
    parse(&bytes)
}
fn parse(bytes: &[u8]) -> Option<Request> {
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    let units: Vec<u16> = bytes
        .as_chunks()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    // One that was cut short doesn't end with a zero.
    let mut parts = units.strip_suffix(&[0])?.split(|&c| c == 0);
    let what = String::from_utf16(parts.next()?).ok()?;
    let target = PathBuf::from(OsString::from_wide(parts.next()?));
    let files: Vec<PathBuf> = parts.map(|p| OsString::from_wide(p).into()).collect();
    let good = match what.as_str() {
        "copy" | "move" => target.is_absolute() && !files.is_empty(),
        "copy to" | "move to" => !files.is_empty(),
        "paste" => target.is_absolute() && files.is_empty(),
        _ => false,
    };
    let whole = good && files.iter().all(|f| f.is_absolute());
    whole.then_some(Request {
        what,
        target,
        files,
    })
}
/// Requests nobody came for and what the part in Explorer wrote down, when Hikyaku goes.
pub fn forget_requests(home: &Path) {
    let _ = fs::remove_file(home.join("Explorer.log"));
    let folder = requests(home);
    let plain = fs::symlink_metadata(&folder)
        .is_ok_and(|m| m.is_dir() && m.file_attributes() & LINK == 0);
    if plain {
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            if entry.path().extension().is_some_and(|x| x == "request") {
                let _ = fs::remove_file(entry.path());
            }
        }
        let _ = fs::remove_dir(&folder);
    }
}

#[cfg(test)]
#[path = "../explorer/lib.rs"]
#[allow(dead_code)]
mod part;

#[cfg(test)]
mod tests {
    use super::*;
    fn own_folder(name: &str) -> PathBuf {
        let folder = std::env::current_dir()
            .unwrap()
            .join(r"local\tests")
            .join(format!("explorer-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        folder
    }
    fn made_up(name: &str) -> (Place, String) {
        let corner = format!(r"Software\Hikyaku-test-explorer-{name}-{}", std::process::id());
        let place = Place {
            exe: own_folder(name).join("Hikyaku.exe"),
            classes: format!(r"{corner}\Classes"),
            key: format!(r"{corner}\Hikyaku\Explorer"),
            noted: format!(r"{corner}\Cached"),
        };
        person().create_subkey(&place.classes).unwrap();
        (place, corner)
    }
    #[test]
    fn it_comes_and_goes_without_a_trace() {
        let (place, corner) = made_up("whole");
        // Another program's entry stays.
        let others = format!(r"{}\Directory\shellex\DragDropHandlers\Other", place.classes);
        let other = person().create_subkey(&others).unwrap().0;
        other.set_value("", &"{other}").unwrap();
        assert!(place.now() == Choice::off() && !place.is_there());
        place.refresh().unwrap();
        assert!(!place.is_there());
        for wanted in [("ask", true), ("hikyaku", false), ("windows", true)] {
            let wanted = Choice::new(wanted.0, wanted.1);
            place.set(&wanted).unwrap();
            place.refresh().unwrap();
            assert_eq!(place.now(), wanted);
            assert_eq!(fs::read(place.part()).unwrap(), PART);
            let has = |id: &str| {
                let at = format!(r"{}\CLSID\{id}\InprocServer32", place.classes);
                person().open_subkey(at).is_ok()
            };
            assert_eq!(
                (has(DROP_ID), has(MENU_ID)),
                (wanted.way != "windows", wanted.menu)
            );
        }
        // What Windows notes about it goes too, and about others stays.
        let notes = person().create_subkey(&place.noted).unwrap().0;
        for id in [DROP_ID, MENU_ID, "{other}"] {
            notes.set_value(format!("{id} 0xFFFF"), &"x").unwrap();
        }
        place.off().unwrap();
        let left: Vec<_> = notes.enum_values().map(|v| v.unwrap().0).collect();
        assert_eq!(left, ["{other} 0xFFFF"]);
        // Ticked in the question: always Windows. The next start tidies up.
        place.set(&Choice::new("ask", false)).unwrap();
        let own = person().create_subkey(&place.key).unwrap().0;
        own.set_value("Way", &"windows").unwrap();
        place.refresh().unwrap();
        assert!(!place.is_there());
        person().open_subkey(&others).unwrap();
        let at = |name: &str| format!(r"{}\{name}", place.classes);
        person().delete_subkey_all(at("Directory")).unwrap();
        let left = person().open_subkey(&place.classes).unwrap();
        assert!(left.enum_keys().all(|k| k.unwrap() == "CLSID"));
        let left = person().open_subkey(at("CLSID")).unwrap();
        assert_eq!(left.enum_keys().count(), 0);
        person().delete_subkey_all(corner).unwrap();
    }
    #[test]
    fn a_part_in_use_is_put_aside_and_goes_later() {
        use windows_sys::Win32::{Foundation::FreeLibrary, System::LibraryLoader::LoadLibraryW};
        let (place, corner) = made_up("busy");
        // A former one, loaded as Explorer has it.
        fs::write(place.part(), [PART, b"former"].concat()).unwrap();
        let name: Vec<u16> = place.part().to_str().unwrap().encode_utf16().chain([0]).collect();
        let held = unsafe { LoadLibraryW(name.as_ptr()) };
        assert!(!held.is_null());
        assert!(fs::remove_file(place.part()).is_err());
        place.set(&Choice::new("ask", true)).unwrap();
        assert_eq!(fs::read(place.part()).unwrap(), PART);
        let old = || {
            let all = fs::read_dir(place.folder()).unwrap().flatten();
            all.filter(|e| e.file_name().to_string_lossy().starts_with(OLD))
                .count()
        };
        assert_eq!(old(), 1);
        unsafe { FreeLibrary(held) };
        place.off().unwrap();
        assert_eq!((old(), place.part().exists()), (0, false));
        person().delete_subkey_all(corner).unwrap();
    }
    fn bytes(parts: &[&str]) -> Vec<u8> {
        let units = parts.iter().flat_map(|p| p.encode_utf16().chain([0]));
        units.flat_map(u16::to_le_bytes).collect()
    }
    #[test]
    fn a_request_is_read_once_and_only_when_whole() {
        let home = own_folder("requests");
        fs::create_dir_all(requests(&home)).unwrap();
        let file = requests(&home).join("1.request");
        let whole = bytes(&["copy", r"E:\飛脚", r"D:\a\b c.txt", r"D:\資料"]);
        fs::write(&file, &whole).unwrap();
        fs::write(home.join("1.request"), &whole).unwrap();
        assert_eq!(take(&home, &home.join("1.request")), None);
        let expected = Request {
            what: "copy".into(),
            target: r"E:\飛脚".into(),
            files: vec![r"D:\a\b c.txt".into(), r"D:\資料".into()],
        };
        assert_eq!(take(&home, &file), Some(expected));
        assert_eq!(take(&home, &file), None);
        assert_eq!(parse(&whole[..whole.len() - 2]), None);
        assert_eq!(parse(&whole[..whole.len() - 1]), None);
        for bad in [
            vec!["copy", r"E:\to"],
            vec!["move", "to", r"D:\a"],
            vec!["copy", r"E:\to", "a"],
            vec!["copy", r"E:\to", r"D:\a", ""],
            vec!["delete", r"E:\to", r"D:\a"],
            vec!["paste", r"E:\to", r"D:\a"],
            vec![],
        ] {
            assert_eq!(parse(&bytes(&bad)), None, "{bad:?}");
        }
        assert!(parse(&bytes(&["paste", r"E:\to"])).is_some());
        assert!(parse(&bytes(&["move to", "", r"D:\a"])).is_some());
        forget_requests(&home);
    }
}
