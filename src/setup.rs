//! Installs and removes Hikyaku, only for this Windows account and without an
//! administrator. Setup is Hikyaku's own file: called "Hikyaku-Setup…" it opens
//! this window, and installing copies that same file. Nothing is downloaded. The
//! only thing it carries inside is the small part for Explorer (`explorer.rs`),
//! which is written only for a person who ticks its box.
//!
//! `--silent` works without a window and says how it went with its exit code.
use crate::explorer;
use hikyaku::{
    transfer::{forget, history, pending},
    words::{self, key, sentences, tr},
};
use serde_json::{Value, json};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind, Read, Write},
    os::windows::{ffi::OsStrExt, fs::MetadataExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::windows::{IconExtWindows, WindowBuilderExtWindows},
    window::WindowBuilder,
};
use windows_sys::Win32::{
    Foundation::*,
    Security::*,
    System::{LibraryLoader::*, Threading::*},
    UI::{Shell::*, WindowsAndMessaging::*},
};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};
use wry::{WebViewBuilder, WebViewBuilderExtWindows};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const EXE: &str = "Hikyaku.exe";
const REPARSE: u32 = 0x400;
#[cfg(test)]
const NO_WINDOW: u32 = 0x0800_0000;

unsafe extern "C" {
    fn shortcut_make(
        at: *const u16,
        exe: *const u16,
        folder: *const u16,
        about: *const u16,
    ) -> bool;
    fn shortcut_is_to(at: *const u16, exe: *const u16) -> bool;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Install,
    Remove,
}
/// Whether this start is the setup's: by its argument, or by its name.
pub fn mode(args: &[String], exe: &Path) -> Option<Mode> {
    let has = |s: &str| args.iter().any(|a| a == s);
    let named = exe
        .file_stem()
        .is_some_and(|s| s.to_string_lossy().to_lowercase().contains("setup"));
    if has("--uninstall") {
        Some(Mode::Remove)
    } else if has("--setup") || named {
        Some(Mode::Install)
    } else {
        None
    }
}

/// Where everything goes. One value holds all of it, so a test never reaches the
/// real one.
#[derive(Clone)]
struct Place {
    program: PathBuf,
    /// Records of transfers, and the page's own folder.
    home: PathBuf,
    start_menu: PathBuf,
    desktop: Option<PathBuf>,
    /// Both under HKEY_CURRENT_USER.
    listed: String,
    settings: String,
    explorer: explorer::Place,
}
/// The program's own place, if what runs here is the installed one.
pub fn installed_here() -> Option<PathBuf> {
    let (exe, me) = (Place::get()?.exe(), std::env::current_exe().ok()?);
    let same = |p: &Path| p.to_string_lossy().to_lowercase();
    (same(&exe) == same(&me)).then_some(exe)
}
impl Place {
    fn get() -> Option<Self> {
        let folder = |id| known_folder(id).filter(|p| p.is_absolute());
        let local = folder(&FOLDERID_LocalAppData)?;
        Some(Self {
            explorer: explorer::Place::new(local.join(r"Programs\Hikyaku").join(EXE)),
            program: local.join(r"Programs\Hikyaku"),
            home: local.join("Hikyaku"),
            start_menu: folder(&FOLDERID_Programs)?.join("Hikyaku.lnk"),
            // It can have moved into OneDrive, so Windows is asked.
            desktop: folder(&FOLDERID_Desktop).map(|d| d.join("Hikyaku.lnk")),
            listed: r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Hikyaku".into(),
            settings: r"Software\Hikyaku".into(),
        })
    }
    fn exe(&self) -> PathBuf {
        self.program.join(EXE)
    }
    fn jobs(&self) -> PathBuf {
        self.home.join("Jobs")
    }
    fn installed(&self) -> Option<String> {
        self.exe().is_file().then(|| {
            RegKey::predef(HKEY_CURRENT_USER)
                .open_subkey(&self.listed)
                .and_then(|k| k.get_value("DisplayVersion"))
                .unwrap_or_default()
        })
    }
    /// A link in place of one of these could lead our work somewhere else.
    fn plain(&self) -> bool {
        let links = [Some(&self.start_menu), self.desktop.as_ref()];
        [
            &self.program,
            &self.exe(),
            &self.fresh(),
            &self.home,
            &self.jobs(),
            &self.explorer.part(),
        ]
        .into_iter()
        .chain(links.into_iter().flatten())
        .all(|p| match fs::symlink_metadata(p) {
            Ok(m) => m.file_attributes() & REPARSE == 0,
            Err(e) => e.kind() == ErrorKind::NotFound,
        })
    }
    /// The new program, until it is proven.
    fn fresh(&self) -> PathBuf {
        self.program.join("Hikyaku.new.exe")
    }
}
fn known_folder(id: &windows_sys::core::GUID) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let mut text = std::ptr::null_mut();
    unsafe {
        let found = SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut text) >= 0;
        let path = found.then(|| {
            let len = (0..).take_while(|&i| *text.add(i) != 0).count();
            std::ffi::OsString::from_wide(std::slice::from_raw_parts(text, len)).into()
        });
        windows_sys::Win32::System::Com::CoTaskMemFree(text.cast());
        path
    }
}
fn wide(p: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    p.as_ref().encode_wide().chain([0]).collect()
}

#[derive(Debug, PartialEq)]
enum Stop {
    /// It is open and doesn't close: a transfer runs, or copies wait.
    Open,
    Newer,
    Link,
    Other(String),
}
impl Stop {
    fn code(&self) -> i32 {
        match self {
            Self::Other(_) => 1,
            Self::Open => 2,
            Self::Newer => 3,
            Self::Link => 4,
        }
    }
    fn text(&self) -> String {
        match self {
            Self::Open => tr("Hikyaku is still open. Let its transfer finish or stop it, close the window, then try again.").into(),
            Self::Newer => tr("A newer Hikyaku is installed already. Remove it first if you really want this older one.").into(),
            Self::Link => tr("Hikyaku’s folder or shortcut is a link to somewhere else, so nothing was changed.").into(),
            Self::Other(s) => s.clone(),
        }
    }
}
fn other(what: &'static str) -> impl Fn(io::Error) -> Stop {
    move |e| Stop::Other(sentences(&[tr(what), &e.to_string()]))
}
/// A scanner may hold a new file for a moment.
fn patient<T>(mut work: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        match work() {
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32 | 33)) && Instant::now() < end => {
                thread::sleep(Duration::from_millis(100));
            }
            done => return done,
        }
    }
}
fn gone(p: &Path) -> io::Result<()> {
    patient(|| match fs::remove_file(p) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        done => done,
    })
}
fn numbers(v: &str) -> Vec<u32> {
    v.split(['.', '-']).map_while(|n| n.parse().ok()).collect()
}

/// Other starts of the program at `exe`, and their windows. Not the helpers nobody sees: the program's event loop
/// has one that counts as visible, and asked to close, it goes and Hikyaku hangs with its window still there.
fn open_windows(exe: &Path) -> Vec<(HWND, u32)> {
    unsafe extern "system" fn each(window: HWND, list: isize) -> i32 {
        let mut id = 0;
        unsafe {
            GetWindowThreadProcessId(window, &mut id);
            let helper = GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0;
            if IsWindowVisible(window) != 0 && !helper && id != GetCurrentProcessId() {
                (*(list as *mut Vec<(HWND, u32)>)).push((window, id));
            }
        }
        1
    }
    let mut all: Vec<(HWND, u32)> = vec![];
    unsafe { EnumWindows(Some(each), &raw mut all as isize) };
    let wanted = exe.to_string_lossy().to_lowercase();
    all.retain(|(_, id)| unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, *id);
        if process.is_null() {
            return false;
        }
        let (mut name, mut len) = ([0u16; 1024], 1024);
        let found = QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &mut len) != 0;
        CloseHandle(process);
        found && String::from_utf16_lossy(&name[..len as usize]).to_lowercase() == wanted
    });
    all
}
/// Asks open windows to close, as their own button does. One with a running
/// transfer stays. Says whether there was one.
fn close_open(exe: &Path) -> Result<bool, Stop> {
    let windows = open_windows(exe);
    if windows.is_empty() {
        return Ok(false);
    }
    let processes = windows
        .iter()
        .map(|w| unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, w.1) })
        .filter(|h| !h.is_null())
        .collect::<Vec<_>>();
    for (window, _) in &windows {
        unsafe { PostMessageW(*window, WM_CLOSE, 0, 0) };
    }
    let end = Instant::now() + Duration::from_secs(6);
    for process in processes {
        let left = end.saturating_duration_since(Instant::now()).as_millis();
        unsafe {
            WaitForSingleObject(process, left as u32);
            CloseHandle(process);
        }
    }
    if open_windows(exe).is_empty() {
        Ok(true)
    } else {
        Err(Stop::Open)
    }
}

fn digest(file: &mut File) -> io::Result<blake3::Hash> {
    let mut hash = blake3::Hasher::new();
    let mut part = vec![0; 1 << 20];
    loop {
        match file.read(&mut part)? {
            0 => return Ok(hash.finalize()),
            n => hash.update(&part[..n]),
        };
    }
}
/// Copies `me` beside its place and reads it back. It isn't started: what runs here is the very same file,
/// and a setup that starts its own copy unseen is what malware does (Bitdefender took Hikyaku and Seikatsu away, 2026-12-23).
fn stage(place: &Place, me: &Path) -> Result<(), Stop> {
    let to = place.fresh();
    let write = || -> io::Result<()> {
        // Nobody can change it while it's read.
        let mut from = OpenOptions::new().read(true).share_mode(1).open(me)?;
        let mut hash = blake3::Hasher::new();
        let mut out = File::create_new(&to)?;
        let mut part = vec![0; 1 << 20];
        loop {
            match from.read(&mut part)? {
                0 => break,
                n => {
                    hash.update(&part[..n]);
                    out.write_all(&part[..n])?;
                }
            }
        }
        out.sync_all()?;
        drop(out);
        if digest(&mut patient(|| File::open(&to))?)? != hash.finalize() {
            return Err(io::Error::other(tr("The copy doesn't match.")));
        }
        Ok(())
    };
    gone(&to)
        .and_then(|()| write())
        .map_err(other(key("Hikyaku couldn’t be written.")))
}

struct Installed {
    /// It was open and we closed it.
    was_open: bool,
    /// Shortcuts and the entry in Windows' list are there.
    whole: bool,
    /// What was wanted in Explorer is done.
    explorer: bool,
}
/// `desktop` and `in_explorer`: None leaves the shortcut, and Explorer, as they are.
fn install(
    place: &Place,
    me: &Path,
    desktop: Option<bool>,
    in_explorer: Option<bool>,
    at: &dyn Fn(f64),
) -> Result<Installed, Stop> {
    if !place.plain() {
        return Err(Stop::Link);
    }
    if place
        .installed()
        .is_some_and(|v| numbers(&v) > numbers(VERSION))
    {
        return Err(Stop::Newer);
    }
    let first = !place.program.exists();
    fs::create_dir_all(&place.program)
        .map_err(other(key("The folder for Hikyaku couldn’t be made.")))?;
    at(0.1);
    // Hikyaku may stay open until the new one lies ready and is proven.
    let result = stage(place, me).and_then(|()| {
        at(0.6);
        let was_open = close_open(&place.exe())?;
        // One step for Windows: the old one or the new one is there, never neither.
        patient(|| fs::rename(place.fresh(), place.exe())).map_err(|e| {
            if matches!(e.raw_os_error(), Some(5 | 32)) {
                Stop::Open
            } else {
                other(key("Hikyaku couldn’t be put in its place."))(e)
            }
        })?;
        Ok(was_open)
    });
    let was_open = match result {
        Ok(v) => v,
        Err(e) => {
            let _ = gone(&place.fresh());
            if first {
                let _ = fs::remove_dir(&place.program);
            }
            return Err(e);
        }
    };
    at(0.8);
    let mut whole = list(place).is_ok();
    whole &= link(place, &place.start_menu);
    if let (Some(link_at), Some(wanted)) = (&place.desktop, desktop) {
        if wanted {
            whole &= link(place, link_at);
        } else {
            unlink(place, link_at);
        }
    }
    let on = place.explorer.now() != explorer::Choice::off();
    let done = match in_explorer {
        Some(false) => place.explorer.off(),
        Some(true) if !on => place.explorer.set(&explorer::Choice::new("ask", true)),
        // The part itself can be a newer one.
        _ => place.explorer.refresh(),
    };
    at(1.0);
    Ok(Installed {
        was_open,
        whole,
        explorer: done.is_ok(),
    })
}
fn link(place: &Place, at: &Path) -> bool {
    if let Some(folder) = at.parent() {
        let _ = fs::create_dir_all(folder);
    }
    let about = wide(tr("Copies files and proves that every copy is right"));
    let (at, exe, folder) = (wide(at), wide(place.exe()), wide(&place.program));
    // COM wants a thread of its own.
    thread::spawn(move || unsafe {
        shortcut_make(at.as_ptr(), exe.as_ptr(), folder.as_ptr(), about.as_ptr())
    })
    .join()
    .unwrap_or(false)
}
/// Only a shortcut to this program goes.
fn unlink(place: &Place, at: &Path) {
    let (text, exe) = (wide(at), wide(place.exe()));
    let ours = at.is_file()
        && thread::spawn(move || unsafe { shortcut_is_to(text.as_ptr(), exe.as_ptr()) })
            .join()
            .unwrap_or(false);
    if ours {
        let _ = gone(at);
    }
}
/// The entry under Installed apps.
fn list(place: &Place) -> io::Result<()> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(&place.listed)?;
    let exe = place.exe();
    let remove = format!("\"{}\" --uninstall", exe.display());
    for (name, value) in [
        ("DisplayName", "Hikyaku"),
        ("DisplayVersion", VERSION),
        ("Publisher", "invictus-1"),
        ("DisplayIcon", &exe.display().to_string()),
        ("InstallLocation", &place.program.display().to_string()),
        ("UninstallString", &remove),
        ("QuietUninstallString", &format!("{remove} --silent")),
    ] {
        key.set_value(name, &value)?;
    }
    key.set_value(
        "EstimatedSize",
        &(fs::metadata(exe)?.len().div_ceil(1024) as u32),
    )?;
    key.set_value("NoModify", &1u32)?;
    key.set_value("NoRepair", &1u32)
}

/// Takes the program away. Never a copied file or an original. `everything`: the
/// records of transfers and the settings too. Returns the folder if some of that
/// couldn't be removed.
/// What a removal had to leave behind.
#[derive(Debug, Default, PartialEq)]
struct Leftover {
    /// Records of transfers.
    history: bool,
    settings: bool,
    /// The page's own folder. There's nothing of the person's in it.
    engine: bool,
    /// Destinations that still have unfinished copies, or may have some.
    copies: Vec<PathBuf>,
}
impl Leftover {
    /// For the page: only what there is.
    fn told(&self, place: &Place) -> Value {
        let folder = |stays: bool, p: PathBuf| stays.then_some(p);
        let copies = self.copies.iter().map(|p| {
            let p = p.to_string_lossy();
            match p.strip_prefix(r"\\?\UNC\") {
                Some(rest) => format!(r"\\{rest}"),
                None => p.trim_start_matches(r"\\?\").to_owned(),
            }
        });
        json!({
            "history": folder(self.history, place.jobs()),
            "settings": self.settings,
            "engine": folder(self.engine, place.home.join("WebView2")),
            "copies": copies.collect::<Vec<_>>(),
        })
    }
}
fn remove(place: &Place, everything: bool, at: &dyn Fn(f64)) -> Result<Leftover, Stop> {
    if !place.plain() {
        return Err(Stop::Link);
    }
    close_open(&place.exe())?;
    at(0.3);
    unlink(place, &place.start_menu);
    if let Some(desktop) = &place.desktop {
        unlink(place, desktop);
    }
    // First out of Explorer: it must not ask for a program that is gone.
    place
        .explorer
        .off()
        .map_err(other(key("Hikyaku couldn’t be taken out of Explorer.")))?;
    explorer::forget_requests(&place.home);
    at(0.5);
    step_aside(place).map_err(other(key("Hikyaku’s program couldn’t be removed.")))?;
    let _ = gone(&place.fresh());
    let _ = fs::remove_dir(&place.program);
    at(0.7);
    // What the page's engine keeps for itself. There's nothing of the person's in it.
    let engine = place.home.join("WebView2");
    let mut left = Leftover {
        engine: plain_folder(&engine) && patient(|| fs::remove_dir_all(&engine)).is_err(),
        ..Default::default()
    };
    let user = RegKey::predef(HKEY_CURRENT_USER);
    if everything {
        left.history = forget_records(&place.jobs(), &mut left.copies).is_err();
        left.settings = matches!(user.delete_subkey_all(&place.settings), Err(e) if e.kind() != ErrorKind::NotFound);
    }
    let _ = fs::remove_dir(&place.home);
    at(0.9);
    let _ = user.delete_subkey_all(&place.listed);
    at(1.0);
    Ok(left)
}
fn plain_folder(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && m.file_attributes() & REPARSE == 0)
}
/// Only our own records, by their name, and with each the unfinished copies it
/// knows of. `copies` gets the places of those that stay.
fn forget_records(jobs: &Path, copies: &mut Vec<PathBuf>) -> io::Result<()> {
    if !plain_folder(jobs) {
        return Ok(());
    }
    let mut whole = Ok(());
    for entry in fs::read_dir(jobs)? {
        let path = entry?.path();
        if path.extension().is_some_and(|x| x == "job") {
            let id = path.file_name().unwrap_or_default().to_string_lossy();
            if let Ok(Some(left)) = forget(jobs, &id, true)
                && !copies.contains(&left.folder)
            {
                copies.push(left.folder);
            }
            // One that can't be read, or has another name than ours.
            whole = whole.and(gone(&path));
        }
    }
    whole?;
    // Something else in it stays, and so does the folder.
    let _ = fs::remove_dir(jobs);
    Ok(())
}
/// A running program can't be deleted, but it can be moved. Windows clears its
/// folder for temporary files itself.
fn step_aside(place: &Place) -> io::Result<()> {
    let exe = place.exe();
    if fs::remove_file(&exe).is_ok() || !exe.exists() {
        return Ok(());
    }
    let name = format!("hikyaku-removed-{}.tmp", std::process::id());
    patient(|| {
        fs::rename(&exe, std::env::temp_dir().join(&name))
            // The folder for temporary files can be on another drive.
            .or_else(|_| fs::rename(&exe, place.program.with_file_name(&name)))
    })
}

/// Started with "Run as administrator" while the person's other programs have
/// fewer rights. Any of them could then put something in our way. Nothing here
/// needs those rights. Where every program has them anyway, this is false.
fn raised() -> bool {
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let (mut kind, mut n) = (0, 0);
        let known = GetTokenInformation(
            token,
            TokenElevationType,
            (&raw mut kind).cast(),
            size_of_val(&kind) as u32,
            &mut n,
        ) != 0;
        CloseHandle(token);
        known && kind == TokenElevationTypeFull
    }
}
/// A message of Windows' own, for when there's no window of ours.
pub fn tell(text: &str) {
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide(text).as_ptr(),
            windows_sys::w!("Hikyaku"),
            MB_OK | MB_ICONWARNING,
        );
    }
}
/// Windows 11 has the part that draws the window. A few Windows 10 PCs don't.
pub fn can_draw() -> bool {
    wry::webview_version().is_ok_and(|v| !v.is_empty())
}
pub const CANT_DRAW: &str = key(
    "This PC is missing Microsoft Edge WebView2, which draws the window.\n\nIt is free. Search for “WebView2 Runtime” on microsoft.com, install it, then open Hikyaku again.",
);

/// Runs the setup and returns its exit code.
pub fn run(mode: Mode, silent: bool) -> i32 {
    // Setups are started from the downloads folder. Nothing beside this one is loaded.
    unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
    let refuse = |text: &str, code| {
        if !silent {
            tell(text);
        }
        code
    };
    if raised() {
        return refuse(
            tr("Hikyaku is only for your own Windows account and needs no administrator. Open this file with a double click."),
            6,
        );
    }
    let (Some(place), Ok(me)) = (Place::get(), std::env::current_exe()) else {
        return refuse(tr("Windows didn’t say where your programs belong."), 1);
    };
    // Held until this program ends.
    let only = unsafe {
        CreateMutexW(std::ptr::null(), 0, windows_sys::w!("Local\\Hikyaku.Setup"));
        GetLastError() != ERROR_ALREADY_EXISTS
    };
    if !only {
        return refuse(tr("Hikyaku’s setup is open already."), 7);
    }
    if silent {
        let done = match mode {
            Mode::Install => install(&place, &me, None, None, &|_| ()).map(|done| {
                if done.was_open {
                    let _ = open(&place);
                }
            }),
            Mode::Remove => remove(&place, false, &|_| ()).map(|_| ()),
        };
        return done.map_or_else(|e| e.code(), |()| 0);
    }
    if !can_draw() {
        tell(tr(CANT_DRAW));
        return 8;
    }
    window(mode, place, me)
}
fn open(place: &Place) -> io::Result<()> {
    Command::new(place.exe())
        .current_dir(&place.program)
        .spawn()
        .map(drop)
}
fn page() -> String {
    include_str!("../setup/index.html")
        .replace(
            "@CSS@",
            concat!(
                include_str!("../ui/themes.css"),
                include_str!("../setup/setup.css")
            ),
        )
        .replace(
            "@SCRIPT@",
            concat!(
                include_str!("../ui/words.js"),
                include_str!("../setup/setup.js")
            ),
        )
        .replace("@WORDS@", &words::json())
}
fn about(place: &Place, mode: Mode) -> Value {
    let theme = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(&place.settings)
        .and_then(|k| k.get_value::<String, _>("Theme"));
    let used = history(&place.jobs()).is_ok_and(|h| !h.is_empty());
    let installed = place.installed();
    json!({"info":{
        "removing": mode == Mode::Remove, "version": VERSION,
        "fresh": installed.is_none(), "installed": installed.filter(|v| !v.is_empty()),
        "desktop": place.desktop.as_ref().is_some_and(|d| d.is_file()),
        "explorer": place.explorer.now() != explorer::Choice::off(),
        "theme": theme.unwrap_or_default(), "used": used,
        "unfinished": pending(&place.jobs()).map_or(0, |p| p.len()),
    }})
}
/// The work, away from the window. Returns what the page shows at the end.
fn work(mode: Mode, place: &Place, me: &Path, choice: &Value, at: &dyn Fn(f64)) -> Value {
    let done = match mode {
        Mode::Install => install(place, me, choice["desktop"].as_bool(), choice["explorer"].as_bool(), at).map(|done| {
            if let Some(theme) = choice["theme"].as_str().filter(|t| t.len() < 20)
                && let Ok((key, _)) =
                    RegKey::predef(HKEY_CURRENT_USER).create_subkey(&place.settings)
            {
                let _ = key.set_value("Theme", &theme);
            }
            let warn = if !done.whole {
                Some(tr("Hikyaku is installed, but Windows refused a shortcut or its entry in the list of apps."))
            } else if !done.explorer {
                Some(tr("Hikyaku is installed, but it couldn’t be added to Explorer. You can try it again in the settings."))
            } else {
                None
            };
            json!({"done":true,"warn":warn})
        }),
        Mode::Remove => remove(place, choice["everything"] == true, at)
            .map(|left| json!({"done":true,"left":left.told(place)})),
    };
    done.unwrap_or_else(|e| json!({"done":true,"error":e.text()}))
}

fn window(mode: Mode, place: Place, me: PathBuf) -> i32 {
    enum Msg {
        Cmd(Value),
        Show(Value),
    }
    let events = EventLoopBuilder::<Msg>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title(tr("Hikyaku Setup"))
        .with_window_icon(tao::window::Icon::from_resource(1, None).ok())
        .with_inner_size(LogicalSize::new(820, 520))
        .with_resizable(false)
        .with_maximizable(false)
        .with_decorations(false)
        .with_undecorated_shadow(true)
        .with_visible(false)
        .build(&events);
    let Ok(window) = window else {
        tell(tr("Windows didn’t open the setup’s window."));
        return 1;
    };
    crate::opens_no_menu(&window);
    if let Some(screen) = window.current_monitor() {
        let (all, own) = (screen.size(), window.outer_size());
        let middle = |a: u32, b: u32| a.saturating_sub(b) as i32 / 2;
        window.set_outer_position(tao::dpi::PhysicalPosition::new(
            screen.position().x + middle(all.width, own.width),
            screen.position().y + middle(all.height, own.height),
        ));
    }
    // The page's engine needs a folder. It goes when the window is closed.
    let profile = std::env::temp_dir().join(format!("hikyaku-setup-{}", std::process::id()));
    let mut context = wry::WebContext::new(Some(profile.clone()));
    let proxy = events.create_proxy();
    let ipc = proxy.clone();
    let web = WebViewBuilder::new_with_web_context(&mut context)
        .with_html(page())
        .with_background_color((16, 20, 28, 255))
        .with_devtools(false)
        .with_default_context_menus(false)
        .with_browser_accelerator_keys(false)
        .with_hotkeys_zoom(false)
        .with_general_autofill_enabled(false)
        .with_navigation_handler({
            let initial = std::cell::Cell::new(true);
            move |url| {
                (url.starts_with("data:text/html;charset=utf-8;base64,") || url == "about:blank")
                    && initial.replace(false)
            }
        })
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_ipc_handler(move |req| {
            if let Ok(v) = serde_json::from_str(req.body()) {
                let _ = ipc.send_event(Msg::Cmd(v));
            }
        })
        .build(&window);
    let Ok(web) = web else {
        tell(tr(CANT_DRAW));
        return 8;
    };
    let mut web = Some(web);
    let (mut busy, mut open_after) = (false, false);
    events.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        let mut close = false;
        match event {
            Event::UserEvent(Msg::Show(v)) => {
                if v["done"] == true {
                    busy = false;
                }
                if let Some(web) = &web {
                    let _ = web.evaluate_script(&format!("window.receive({v})"));
                }
            }
            Event::UserEvent(Msg::Cmd(v)) => match v["cmd"].as_str().unwrap_or("") {
                "ready" => {
                    let _ = proxy.send_event(Msg::Show(about(&place, mode)));
                    window.set_visible(true);
                    window.set_focus();
                }
                "drag" => {
                    let _ = window.drag_window();
                }
                "min" => window.set_minimized(true),
                "close" => close = true,
                "open" => (close, open_after) = (true, true),
                "work" if !busy => {
                    busy = true;
                    let (place, me, proxy) = (place.clone(), me.clone(), proxy.clone());
                    thread::spawn(move || {
                        let at = |x: f64| {
                            let _ = proxy.send_event(Msg::Show(json!({ "progress": x })));
                        };
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            work(mode, &place, &me, &v, &at)
                        }));
                        let result = result.unwrap_or_else(|_| {
                            json!({"done":true,"error":tr("Something unexpected stopped the setup. Try again.")})
                        });
                        let _ = proxy.send_event(Msg::Show(result));
                    });
                }
                _ => (),
            },
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => close = true,
            _ => (),
        }
        // Half done is never a good moment to go.
        if close && !busy && web.is_some() {
            if open_after {
                let _ = open(&place);
            }
            window.set_visible(false);
            drop(web.take());
            let _ = &context;
            // The engine lets go of its folder a moment after its window is gone.
            let (sent, gone) = mpsc::channel();
            let folder = profile.clone();
            thread::spawn(move || {
                let _ = patient(|| fs::remove_dir_all(&folder));
                let _ = sent.send(());
            });
            let _ = gone.recv_timeout(Duration::from_secs(6));
            *flow = ControlFlow::Exit;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;

    fn made_up(name: &str) -> (PathBuf, Place) {
        let base = std::env::current_dir()
            .unwrap()
            .join(r"local\tests")
            .join(format!("setup-{name}-{}", std::process::id()));
        fs::create_dir_all(&base).unwrap();
        let corner = format!(r"Software\Hikyaku-test-{name}-{}", std::process::id());
        let place = Place {
            program: base.join(r"Programs\Hikyaku"),
            home: base.join("data"),
            start_menu: base.join(r"menu\Hikyaku.lnk"),
            desktop: Some(base.join(r"desk\Hikyaku.lnk")),
            listed: format!(r"{corner}\Listed"),
            settings: format!(r"{corner}\Settings"),
            explorer: explorer::Place {
                exe: base.join(r"Programs\Hikyaku\Hikyaku.exe"),
                classes: format!(r"{corner}\Classes"),
                key: format!(r"{corner}\Settings\Explorer"),
                noted: format!(r"{corner}\Cached"),
            },
        };
        (base, place)
    }
    fn forget_corner(place: &Place) {
        let corner = place.listed.rsplit_once('\\').unwrap().0;
        let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(corner);
    }
    /// The smallest program that ends well with any argument.
    fn harmless() -> PathBuf {
        static MADE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        MADE.get_or_init(|| {
            let base = std::env::current_dir()
                .unwrap()
                .join(r"local\tests")
                .join(format!("small-{}", std::process::id()));
            fs::create_dir_all(&base).unwrap();
            fs::write(base.join("small.rs"), "fn main() {}").unwrap();
            let made = Command::new("rustc")
                .args(["small.rs", "-o", "small.exe"])
                .current_dir(&base)
                .creation_flags(NO_WINDOW)
                .status();
            assert!(made.unwrap().success());
            base.join("small.exe")
        })
        .clone()
    }

    #[test]
    fn the_name_or_the_argument_makes_it_a_setup() {
        let of = |exe: &str, args: &[&str]| {
            mode(
                &args.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
                Path::new(exe),
            )
        };
        assert_eq!(of("Hikyaku-Setup-0.3.0 (1).exe", &[]), Some(Mode::Install));
        assert_eq!(
            of("Hikyaku.exe", &["--uninstall", "--silent"]),
            Some(Mode::Remove)
        );
        assert_eq!(of("Hikyaku-Portable-0.3.0.exe", &[]), None);
        assert_eq!(of(r"C:\Setup\Hikyaku.exe", &[r"D:\setup files"]), None);
    }

    #[test]
    fn installs_updates_and_removes_only_its_own() {
        let (base, place) = made_up("whole");
        let me = harmless();
        let seen = std::cell::RefCell::new(vec![]);
        let done = install(&place, &me, Some(true), Some(true), &|x| seen.borrow_mut().push(x)).unwrap();
        assert!(done.whole && done.explorer && !done.was_open);
        assert_eq!(place.explorer.now(), explorer::Choice::new("ask", true));
        assert!(seen.borrow().is_sorted() && seen.borrow().last() == Some(&1.0));
        assert_eq!(fs::read(place.exe()).unwrap(), fs::read(&me).unwrap());
        assert!(!place.fresh().exists());
        assert_eq!(place.installed().as_deref(), Some(VERSION));
        let desk = place.desktop.clone().unwrap();
        assert!(place.start_menu.is_file() && desk.is_file());
        // Again, without the desktop.
        install(&place, &me, Some(false), None, &|_| ()).unwrap();
        assert!(!desk.exists() && place.start_menu.is_file());
        // An update changes nothing in Explorer, and a second tick not what was chosen since.
        let always = explorer::Choice::new("hikyaku", false);
        place.explorer.set(&always).unwrap();
        for ticked in [None, Some(true)] {
            install(&place, &me, None, ticked, &|_| ()).unwrap();
            assert_eq!(place.explorer.now(), always);
        }

        // Somebody's own shortcut with our name leads elsewhere, and a note lies beside records.
        let (at, exe, dir, text) = (wide(&desk), wide(&me), wide(&base), wide("x"));
        assert!(unsafe { shortcut_make(at.as_ptr(), exe.as_ptr(), dir.as_ptr(), text.as_ptr()) });
        fs::create_dir_all(place.jobs()).unwrap();
        fs::write(place.jobs().join("1-2.job"), "x").unwrap();
        fs::write(place.jobs().join("note.txt"), "mine").unwrap();
        fs::write(place.program.join("mine.txt"), "mine").unwrap();
        fs::create_dir_all(place.home.join(r"WebView2\Cache")).unwrap();
        // The records stay unless the person says otherwise.
        assert_eq!(remove(&place, false, &|_| ()).unwrap(), Leftover::default());
        assert!(!place.exe().exists() && !place.start_menu.exists());
        assert!(!place.explorer.part().exists());
        assert_eq!(place.explorer.now(), explorer::Choice::off());
        assert!(desk.is_file() && place.program.join("mine.txt").is_file());
        assert!(place.jobs().join("1-2.job").is_file());
        assert!(!place.home.join("WebView2").exists());
        assert!(
            RegKey::predef(HKEY_CURRENT_USER)
                .open_subkey(&place.listed)
                .is_err()
        );
        assert_eq!(remove(&place, true, &|_| ()).unwrap(), Leftover::default());
        assert!(!place.jobs().join("1-2.job").exists());
        assert!(place.jobs().join("note.txt").is_file());
        forget_corner(&place);
    }

    /// A transfer that didn't get to its end, with an unfinished copy beside the others.
    fn interrupted(base: &Path, place: &Place, name: &str) -> (PathBuf, PathBuf) {
        use hikyaku::transfer::{Control, Job, run_saved};
        let (from, to) = (base.join(name).join("from"), base.join(name).join("to"));
        fs::create_dir_all(&from).unwrap();
        fs::create_dir_all(&to).unwrap();
        fs::write(from.join("a"), "a").unwrap();
        fs::write(from.join("b"), "b").unwrap();
        let before = pending(&place.jobs()).unwrap().len();
        // One of them is in use, so the transfer stays unfinished.
        let _held = fs::File::options().read(true).write(true).share_mode(0).open(from.join("b"));
        let job: Job = serde_json::from_value(json!({"sources":[from],"destination":to,"mode":"copy",
            "conflict":"skip","algorithm":"BLAKE3","workers":0})).unwrap();
        run_saved(&job, &Control::default(), &place.jobs()).unwrap();
        let all = pending(&place.jobs()).unwrap();
        assert_eq!(all.len(), before + 1);
        let id = all.iter().map(|p| p.id()).max().unwrap();
        let mark = &blake3::hash(id.as_bytes()).to_hex()[..16];
        let part = to.join("from").join(format!("b.hikyaku-1-1-{mark}-partial"));
        fs::write(&part, "half").unwrap();
        (to, part)
    }
    #[test]
    fn removing_the_history_names_what_stays() {
        let (base, place) = made_up("history");
        install(&place, &harmless(), None, None, &|_| ()).unwrap();
        let (near, part) = interrupted(&base, &place, "near");
        let somebodys = near.join("from").join("x.hikyaku-1-1-0123456789abcdef-partial");
        fs::write(&somebodys, "theirs").unwrap();
        let (far, lost) = interrupted(&base, &place, "far");
        let away = base.join("away");
        fs::rename(&far, &away).unwrap();
        // With the history kept, its copies are still known.
        assert_eq!(remove(&place, false, &|_| ()).unwrap(), Leftover::default());
        assert!(part.is_file() && pending(&place.jobs()).unwrap().len() == 2);

        install(&place, &harmless(), None, None, &|_| ()).unwrap();
        let left = remove(&place, true, &|_| ()).unwrap();
        assert!(!part.exists() && somebodys.is_file() && near.join("from/a").is_file());
        assert!(!place.jobs().exists());
        assert_eq!(left.copies.len(), 1);
        assert!(left.copies[0].ends_with(far.strip_prefix(&base).unwrap()));
        assert!(!left.history && !left.engine && !left.settings);
        let told = left.told(&place)["copies"][0].as_str().unwrap().to_owned();
        assert!(!told.starts_with(r"\\?\") && told.ends_with(r"far\to"));
        assert!(away.join("from").join(lost.file_name().unwrap()).is_file());
        forget_corner(&place);
    }
    #[test]
    fn a_stuck_folder_of_the_window_is_not_called_history() {
        let (_, place) = made_up("engine");
        install(&place, &harmless(), None, None, &|_| ()).unwrap();
        let engine = place.home.join("WebView2");
        fs::create_dir_all(&engine).unwrap();
        fs::write(engine.join("lock"), "x").unwrap();
        let held = fs::File::options().read(true).share_mode(1).open(engine.join("lock"));
        let left = remove(&place, true, &|_| ()).unwrap();
        assert_eq!(left, Leftover { engine: true, ..Default::default() });
        drop(held);
        forget_corner(&place);
    }

    #[test]
    fn nothing_is_started_by_an_installation() {
        let code = include_str!("setup.rs").split("mod tests").next().unwrap();
        assert_eq!(code.matches("Command::new").count(), 1, "only `open`, when the person asks for it");
    }

    #[test]
    fn a_program_that_cant_be_read_changes_nothing() {
        let (base, place) = made_up("blocked");
        install(&place, &harmless(), None, None, &|_| ()).unwrap();
        let before = fs::read(place.exe()).unwrap();
        assert!(matches!(
            install(&place, &base.join("gone.exe"), None, Some(true), &|_| ()).err(),
            Some(Stop::Other(_))
        ));
        assert_eq!(fs::read(place.exe()).unwrap(), before);
        assert!(!place.fresh().exists() && !place.explorer.part().exists());
        forget_corner(&place);
    }

    #[test]
    fn an_older_setup_and_a_link_are_refused() {
        let (base, place) = made_up("refused");
        install(&place, &harmless(), None, None, &|_| ()).unwrap();
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(&place.listed)
            .unwrap();
        key.set_value("DisplayVersion", &"99.0.0").unwrap();
        assert_eq!(
            install(&place, &harmless(), None, None, &|_| ()).err(),
            Some(Stop::Newer)
        );
        forget_corner(&place);

        let elsewhere = base.join("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();
        fs::write(elsewhere.join("1-2.job"), "theirs").unwrap();
        fs::create_dir_all(&place.home).unwrap();
        let made = Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(place.jobs())
            .arg(&elsewhere)
            .creation_flags(NO_WINDOW)
            .output()
            .unwrap();
        assert!(made.status.success());
        assert_eq!(remove(&place, true, &|_| ()).err(), Some(Stop::Link));
        assert!(elsewhere.join("1-2.job").is_file() && place.exe().is_file());
        fs::remove_dir(place.jobs()).unwrap();
    }
}
