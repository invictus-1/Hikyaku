//! The part of Hikyaku that Explorer loads, once the person has switched it on.
//!
//! Windows asks the programs registered under "DragDropHandlers" each time files
//! are pasted into a folder or dropped on one, and under "ContextMenuHandlers"
//! for a right click. This answers, and that is all it does. It reads names, never
//! a file, and it copies nothing. When the person wants Hikyaku, it writes the
//! names into a request and starts Hikyaku with it. Whenever anything is unclear it
//! says nothing, and Windows copies as always.
//!
//! No packages: `build.rs` builds it with nothing but Rust itself.
use std::{
    cell::{Cell, RefCell},
    ffi::{OsString, c_void},
    os::windows::ffi::{OsStrExt, OsStringExt},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::{

        atomic::{AtomicIsize, AtomicU32, Ordering::SeqCst},
    },
    time::{Duration, Instant},
};

type Hr = i32;
type Ptr = *mut c_void;
const S_OK: Hr = 0;
const S_FALSE: Hr = 1;
const E_FAIL: Hr = 0x8000_4005u32 as i32;
const E_NOTIMPL: Hr = 0x8000_4001u32 as i32;
const E_NOINTERFACE: Hr = 0x8000_4002u32 as i32;
const E_POINTER: Hr = 0x8000_4003u32 as i32;
const CLASS_E_NOAGGREGATION: Hr = 0x8004_0110u32 as i32;
const CLASS_E_CLASSNOTAVAILABLE: Hr = 0x8004_0111u32 as i32;

#[repr(C)]
#[derive(PartialEq, Eq, Clone, Copy)]
pub struct Guid(u32, u16, u16, [u8; 8]);
const fn shell_id(first: u32) -> Guid {
    Guid(first, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46])
}
const IUNKNOWN: Guid = shell_id(0);
const ICLASSFACTORY: Guid = shell_id(1);
const ISHELLEXTINIT: Guid = shell_id(0x0002_14E8);
const ICONTEXTMENU: Guid = shell_id(0x0002_14E4);
/// Asked when files are pasted.
const DROP: Guid = Guid(0x3F0C_7A11, 0x5D2E, 0x4C8B, [0x9A, 0x36, 0x71, 0xE4, 0x0B, 0xD5, 0x28, 0xC1]);
/// Asked for a right click.
const MENU: Guid = Guid(0x3F0C_7A12, 0x5D2E, 0x4C8B, [0x9A, 0x36, 0x71, 0xE4, 0x0B, 0xD5, 0x28, 0xC1]);
#[repr(C)]
struct Format {
    kind: u16,
    device: Ptr,
    aspect: u32,
    index: i32,
    medium: u32,
}
#[repr(C)]
struct Medium {
    kind: u32,
    data: Ptr,
    owner: Ptr,
}
#[repr(C)]
struct Invoke {
    size: u32,
    mask: u32,
    window: Ptr,
    verb: *const u8,
    parameters: *const u8,
    directory: *const u8,
    show: i32,
    key: u32,
    icon: Ptr,
}
#[repr(C, packed)]
struct Button(i32, *const u16);
#[repr(C, packed)]
struct Dialog {
    size: u32,
    parent: Ptr,
    instance: Ptr,
    flags: u32,
    common: u32,
    title: *const u16,
    icon: Ptr,
    question: *const u16,
    content: *const u16,
    button_count: u32,
    buttons: *const Button,
    default: i32,
    radio_count: u32,
    radios: *const Button,
    default_radio: i32,
    tick: *const u16,
    more: *const u16,
    more_open: *const u16,
    more_closed: *const u16,
    foot_icon: Ptr,
    foot: *const u16,
    callback: Ptr,
    data: isize,
    width: u32,
}
#[repr(C)]
struct Startup {
    size: u32,
    texts: [*const u16; 3],
    numbers: [u32; 8],
    show: u16,
    more: u16,
    rest: Ptr,
    pipes: [Ptr; 3],
}
#[repr(C)]
struct Started {
    process: Ptr,
    thread: Ptr,
    ids: [u32; 2],
}

#[link(name = "kernel32")]
unsafe extern "system" {
    #[cfg(not(test))]
    fn DisableThreadLibraryCalls(module: Ptr) -> i32;
    fn GetLocalTime(time: *mut u16);
    fn LoadLibraryExW(name: *const u16, file: Ptr, flags: u32) -> Ptr;
    fn GetProcAddress(module: Ptr, name: *const u8) -> Ptr;
    fn GlobalLock(h: Ptr) -> Ptr;
    fn GlobalUnlock(h: Ptr) -> i32;
    fn GlobalSize(h: Ptr) -> usize;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetVolumePathNameW(path: *const u16, root: *mut u16, n: u32) -> i32;
    fn GetFileAttributesW(path: *const u16) -> u32;
    fn CloseHandle(h: Ptr) -> i32;
    fn GetLastError() -> u32;
    fn CreateProcessW(
        exe: *const u16,
        line: *mut u16,
        process: Ptr,
        thread: Ptr,
        inherit: i32,
        flags: u32,
        surroundings: Ptr,
        folder: *const u16,
        startup: *const Startup,
        started: *mut Started,
    ) -> i32;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClipboardFormatW(name: *const u16) -> u32;
    fn IsClipboardFormatAvailable(kind: u32) -> i32;
    fn GetMenuItemID(menu: Ptr, i: i32) -> u32;
    fn GetMenuItemCount(menu: Ptr) -> i32;
    fn InsertMenuW(menu: Ptr, at: u32, flags: u32, id: usize, text: *const u16) -> i32;
    fn GetMenuDefaultItem(menu: Ptr, by_position: u32, flags: u32) -> u32;
    fn SetMenuDefaultItem(menu: Ptr, id: u32, by_position: u32) -> i32;
    fn GetActiveWindow() -> Ptr;
    fn SetForegroundWindow(window: Ptr) -> i32;
    #[cfg(not(test))]
    fn MessageBoxW(parent: Ptr, text: *const u16, title: *const u16, kind: u32) -> i32;
    fn DestroyIcon(icon: Ptr) -> i32;
}
#[link(name = "shell32")]
unsafe extern "system" {
    fn DragQueryFileW(h: Ptr, i: u32, name: *mut u16, n: u32) -> u32;
    fn SHGetPathFromIDListEx(pidl: *const c_void, path: *mut u16, n: u32, flags: u32) -> i32;
    fn SHGetKnownFolderPath(id: *const Guid, flags: u32, token: Ptr, path: *mut *mut u16) -> Hr;
    fn ExtractIconExW(file: *const u16, i: i32, large: *mut Ptr, small: *mut Ptr, n: u32) -> u32;
}
#[link(name = "ole32")]
unsafe extern "system" {
    fn ReleaseStgMedium(medium: *mut Medium);
    fn CoTaskMemFree(p: Ptr);
}
#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(root: isize, key: *const u16, name: *const u16, kinds: u32, kind: *mut u32, data: Ptr, n: *mut u32) -> u32;
    fn RegSetKeyValueW(root: isize, key: *const u16, name: *const u16, kind: u32, data: *const c_void, n: u32) -> u32;
}
const LOCAL: Guid = Guid(0xF1B3_2785, 0x6FBA, 0x4FCF, [0x9D, 0x55, 0x7B, 0x8E, 0x7F, 0x15, 0x70, 0x91]);
const PERSON: isize = 0x8000_0001u32 as i32 as isize;

fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}
fn from_wide(b: &[u16]) -> PathBuf {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    OsString::from_wide(&b[..end]).into()
}

// ------------------------------------------------------------ what Hikyaku left for us

/// Marks a text for Hikyaku's list of translations.
const fn key(text: &'static str) -> &'static str {
    text
}
include!("shared.rs");

/// What happened, one line each, in "Explorer.log" beside Hikyaku's own things: fixed words and numbers, never a name of a
/// file or folder. It begins anew at 64 KB. Whatever goes wrong with it is of no concern.
fn note(what: &str, numbers: &[i64]) {
    // Switched off or uninstalled, it leaves nothing behind.
    if cfg!(test) || setting("Way").is_none() {
        return;
    }
    let mut t = [0u16; 8];
    // SAFETY: room for Windows' eight numbers of a time.
    unsafe { GetLocalTime(t.as_mut_ptr()) };
    let said: String = numbers.iter().map(|n| format!(" {n}")).collect();
    let line = format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03} {what}{said}\r\n", t[0], t[1], t[3], t[4], t[5], t[6], t[7]);
    let Some(file) = known(&LOCAL).map(|l| l.join(r"Hikyaku\Explorer.log")) else {
        return;
    };
    let full = std::fs::metadata(&file).is_ok_and(|m| m.len() > 64 << 10);
    let open = std::fs::OpenOptions::new().create(true).append(!full).write(true).truncate(full).open(&file);
    if let Ok(mut f) = open {
        use std::io::Write;
        let _ = f.write_all(line.as_bytes());
    }
}
/// A value there, up to 4,000 letters.
fn setting(name: &str) -> Option<String> {
    let mut b = vec![0u16; 4000];
    let mut n = 8000;
    // SAFETY: Windows is told the room in bytes, and ends the text with a zero.
    let found = unsafe {
        RegGetValueW(PERSON, wide(KEY).as_ptr(), wide(name).as_ptr(), 2, null_mut(), b.as_mut_ptr().cast(), &mut n)
    };
    (found == 0).then(|| from_wide(&b).to_string_lossy().into_owned())
}
fn remember(name: &str, value: &str) {
    let v = wide(value);
    // SAFETY: a zero-terminated text with its size in bytes.
    unsafe { RegSetKeyValueW(PERSON, wide(KEY).as_ptr(), wide(name).as_ptr(), 1, v.as_ptr().cast(), v.len() as u32 * 2) };
}
fn text(name: &str) -> String {
    setting(name).filter(|t| !t.is_empty()).unwrap_or_else(|| {
        let own = TEXTS.iter().find(|t| t.0 == name);
        own.map_or(String::new(), |t| t.1.to_owned())
    })
}
fn program() -> Option<PathBuf> {
    // A test doesn't depend on what is installed.
    if cfg!(test) {
        return std::env::current_exe().ok();
    }
    let exe = PathBuf::from(setting("Program")?);
    (exe.is_absolute() && exe.is_file()).then_some(exe)
}

// ------------------------------------------------------------ what is dropped, and whether it is for Hikyaku

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Copy,
    Move,
}
/// Everything about a drop that counts, so that a test can make one up.
pub struct Dropped<'a> {
    pub kind: Kind,
    pub files: &'a [PathBuf],
    pub target: &'a Path,
}
/// What this has to know about the PC.
pub trait Pc {
    /// The root of the drive a path is on, if it is an ordinary one of this PC.
    fn drive(&self, path: &Path) -> Option<PathBuf>;
    /// An ordinary file or folder that is here in full.
    fn plain(&self, path: &Path) -> bool;
    /// A link to another place.
    fn link(&self, path: &Path) -> bool;
    fn desktop(&self) -> Option<PathBuf>;
    fn temporary(&self) -> PathBuf;
}
fn same(a: &Path, b: &Path) -> bool {
    a.as_os_str().to_string_lossy().to_lowercase() == b.as_os_str().to_string_lossy().to_lowercase()
}
fn inside(a: &Path, b: &Path) -> bool {
    a.ancestors().any(|x| same(x, b))
}
/// More at once than anybody chooses by hand goes to Windows.
const MOST: usize = 50_000;
/// 0 for a drop Hikyaku can take over. All others are Windows' own, as always, each with its reason as a number.
pub fn why_not(d: &Dropped, pc: &impl Pc) -> i64 {
    let Some(to) = pc.drive(d.target) else {
        return 1;
    };
    let begin = Instant::now();
    if d.files.is_empty() {
        return 2;
    }
    if d.files.len() > MOST {
        return 3;
    }
    if !pc.desktop().is_some_and(|desk| !same(&desk, d.target)) {
        return 4;
    }
    if !pc.plain(d.target) {
        return 5;
    }
    let of_one = |f: &PathBuf| {
        // Looking at a slow drive for long would hold up Explorer.
        if begin.elapsed() >= Duration::from_secs(1) {
            return 6;
        }
        if f.file_name().is_none() {
            return 7;
        }
        if !f.parent().is_some_and(|p| !same(p, d.target)) {
            return 8;
        }
        if inside(d.target, f) {
            return 9;
        }
        // Programs clear their own files there away after a drop.
        if inside(f, &pc.temporary()) {
            return 10;
        }
        // The drive it lies on: a link itself would name the one it leads to.
        match f.parent().and_then(|p| pc.drive(p)) {
            None => 12,
            // On one drive a move is only a new name.
            Some(from) if d.kind == Kind::Move && same(&from, &to) => 13,
            _ => 0,
        }
    };
    if let Some(why) = d.files.iter().map(of_one).find(|&n| n != 0) {
        return why;
    }
    // Hikyaku names a link or a file that is only online, leaves it where it is and does the rest. One link among many
    // must not send them all to Windows without a word. And never a link alone either: Windows follows it when it moves,
    // and empties the place it leads to.
    if d.files.iter().any(|f| pc.plain(f) || pc.link(f)) { 0 } else { 11 }
}
/// "D:\…". Network places and Windows' special forms are its own.
fn letter(path: &Path) -> bool {
    let name = path.to_string_lossy();
    let b = name.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && &b[1..3] == b":\\"
}
/// `why_not`, but a drive that doesn't answer can't hold up Explorer: then it is Windows' own.
fn in_time(kind: Kind, files: &[PathBuf], target: &Path) -> i64 {
    let (files, target) = (files.to_vec(), target.to_owned());
    let (send, answer) = std::sync::mpsc::channel();
    // While the thread lives this may not be let go of. One that never ends keeps it.
    ALIVE.fetch_add(1, SeqCst);
    let thread = std::thread::Builder::new().spawn(move || {
        let why = why_not(&Dropped { kind, files: &files, target: &target }, &Windows);
        let _ = send.send(why);
        if matches!(why, 0 | 5 | 11) {
            not_plain(&files, &target);
        }
    });
    let Ok(thread) = thread else {
        ALIVE.fetch_sub(1, SeqCst);
        return 20;
    };
    let Ok(why) = answer.recv_timeout(Duration::from_millis(1500)) else {
        return 21;
    };
    let _ = thread.join();
    ALIVE.fetch_sub(1, SeqCst);
    why
}
/// What the ones that aren't ordinary are, for the log: how many, and Windows' numbers for their kind.
fn not_plain(files: &[PathBuf], target: &Path) {
    let begin = Instant::now();
    let (mut looked, mut gone, mut special, mut bits) = (0, 0, 0, 0);
    for f in files.iter().take_while(|_| begin.elapsed() < Duration::from_millis(300)) {
        looked += 1;
        match kind_on_disk(f) {
            u32::MAX => gone += 1,
            a if a & SPECIAL != 0 => {
                special += 1;
                bits |= a;
            }
            _ => {}
        }
    }
    let folder = kind_on_disk(target);
    if gone + special == 0 && folder & SPECIAL == 0 {
        return;
    }
    note("paste: looked at, not there, special, their numbers, the folder's", &[looked, gone, special, bits as i64, if folder == u32::MAX { -1 } else { folder as i64 }]);
}
/// Links, encrypted files, and files that are only online.
const SPECIAL: u32 = 0x400 | 0x1000 | 0x4000 | 0x4_0000 | 0x40_0000;
/// Windows' numbers for what is at this path. All bits: nothing is.
fn kind_on_disk(path: &Path) -> u32 {
    // SAFETY: a zero-terminated text.
    unsafe { GetFileAttributesW(wide(path).as_ptr()) }
}
struct Windows;
impl Pc for Windows {
    fn drive(&self, path: &Path) -> Option<PathBuf> {
        if !letter(path) {
            return None;
        }
        let mut root = vec![0u16; 1024];
        // SAFETY: zero-terminated text in, room with its size out.
        unsafe {
            if GetVolumePathNameW(wide(path).as_ptr(), root.as_mut_ptr(), 1024) == 0 || !matches!(GetDriveTypeW(root.as_ptr()), 2 | 3) {
                return None;
            }
        }
        Some(from_wide(&root))
    }
    fn plain(&self, path: &Path) -> bool {
        // One that isn't there has all bits.
        kind_on_disk(path) & SPECIAL == 0
    }
    fn link(&self, path: &Path) -> bool {
        let a = kind_on_disk(path);
        // What is only online can be told as one too.
        a != u32::MAX && a & 0x400 != 0 && a & SPECIAL & !0x400 == 0
    }
    fn desktop(&self) -> Option<PathBuf> {
        const DESKTOP: Guid = Guid(0xB4BF_CC3A, 0xDB2C, 0x424C, [0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87, 0xC6, 0x41]);
        known(&DESKTOP)
    }
    fn temporary(&self) -> PathBuf {
        std::env::temp_dir()
    }
}
fn known(id: &Guid) -> Option<PathBuf> {
    let mut p = null_mut();
    // SAFETY: Windows gives a zero-terminated text that is ours to free.
    unsafe {
        let found = SHGetKnownFolderPath(id, 0, null_mut(), &mut p) >= 0 && !p.is_null();
        let path = found.then(|| {
            let n = (0..).take_while(|&i| *p.add(i) != 0).count();
            OsString::from_wide(std::slice::from_raw_parts(p, n)).into()
        });
        CoTaskMemFree(p.cast());
        path
    }
}
/// The files in what is dragged or pasted. None if there is anything in it that isn't one.
unsafe fn files_of(data: Ptr) -> Option<Vec<PathBuf>> {
    unsafe {
        let m = medium(data, 15)?;
        let list = (0..DragQueryFileW(m.data, u32::MAX, null_mut(), 0))
            .map(|i| {
                let n = DragQueryFileW(m.data, i, null_mut(), 0);
                let mut b = vec![0u16; n as usize + 1];
                (n > 0 && DragQueryFileW(m.data, i, b.as_mut_ptr(), n + 1) == n).then(|| from_wide(&b))
            })
            .collect::<Option<Vec<_>>>();
        list.filter(|l| !l.is_empty())
    }
}
impl Drop for Medium {
    fn drop(&mut self) {
        // SAFETY: Windows gave it to us, and only once.
        unsafe { ReleaseStgMedium(self) }
    }
}
unsafe fn medium(data: Ptr, kind: u16) -> Option<Medium> {
    type GetData = unsafe extern "system" fn(Ptr, *const Format, *mut Medium) -> Hr;
    if data.is_null() {
        return None;
    }
    let want = Format { kind, device: null_mut(), aspect: 1, index: -1, medium: 1 };
    let mut m = Medium { kind: 0, data: null_mut(), owner: null_mut() };
    // SAFETY: `data` is an IDataObject. GetData is the first method after IUnknown's three.
    unsafe {
        let get = std::mem::transmute::<usize, GetData>(*(*(data as *const *const usize)).add(3));
        (get(data, &want, &mut m) >= 0 && m.kind == 1 && !m.data.is_null()).then_some(m)
    }
}
/// The four bytes of a small entry, such as what was cut or copied.
unsafe fn number(data: Ptr, name: &str) -> Option<u32> {
    unsafe {
        let m = medium(data, RegisterClipboardFormatW(wide(name).as_ptr()) as u16)?;
        let at = GlobalLock(m.data);
        let n = (!at.is_null() && GlobalSize(m.data) >= 4).then(|| at.cast::<u32>().read_unaligned());
        GlobalUnlock(m.data);
        n
    }
}

// ------------------------------------------------------------ the question, and the start

#[derive(Clone, Copy, PartialEq, Debug)]
enum Answer {
    Hikyaku,
    Windows,
    Nobody,
}
/// Windows' own question window. Without one, Windows copies.
fn ask(kind: Kind, files: &[PathBuf], target: &Path) -> Answer {
    type Show = unsafe extern "system" fn(*const Dialog, *mut i32, *mut i32, *mut i32) -> Hr;
    const LINKS: u32 = 0x10;
    const CANCEL: u32 = 0x8;
    const OWN_ICON: u32 = 0x2;
    const TO_PARENT: u32 = 0x1000;
    let first = files[0].file_name().unwrap_or_default().to_string_lossy();
    let route = text(if files.len() > 1 { "RouteMore" } else { "Route" })
        .replace("{n}", &(files.len() - 1).to_string())
        .replace("{folder}", &target.display().to_string())
        .replace("{name}", &first);
    let said = |name: &str| wide(text(name));
    let (question, route) = (said(if kind == Kind::Copy { "AskCopy" } else { "AskMove" }), wide(route));
    let (hikyaku, windows, always, later) = (said("ByHikyaku"), said("ByWindows"), said("Always"), said("Later"));
    let (title, cancel) = (wide("Hikyaku"), said("Cancel"));
    let buttons = [Button(101, hikyaku.as_ptr()), Button(102, windows.as_ptr()), Button(2, cancel.as_ptr())];
    let mut icon = null_mut();
    let (mut pressed, mut ticked) = (0, 0);
    // SAFETY: all texts outlive the call, which returns when the window is closed.
    let shown = unsafe {
        if let Some(exe) = program() {
            ExtractIconExW(wide(exe).as_ptr(), 0, &mut icon, null_mut(), 1);
        }
        let parts = LoadLibraryExW(wide("comctl32.dll").as_ptr(), null_mut(), 0);
        let show = if parts.is_null() { null_mut() } else { GetProcAddress(parts, c"TaskDialogIndirect".as_ptr().cast()) };
        if show.is_null() {
            return Answer::Windows;
        }
        let parent = GetActiveWindow();
        let d = Dialog {
            size: size_of::<Dialog>() as u32,
            parent,
            instance: null_mut(),
            flags: LINKS | CANCEL | if icon.is_null() { 0 } else { OWN_ICON } | if parent.is_null() { 0 } else { TO_PARENT },
            common: 0,
            title: title.as_ptr(),
            icon,
            question: question.as_ptr(),
            content: route.as_ptr(),
            button_count: 3,
            buttons: buttons.as_ptr(),
            default: 101,
            radio_count: 0,
            radios: null(),
            default_radio: 0,
            tick: always.as_ptr(),
            more: null(),
            more_open: null(),
            more_closed: null(),
            foot_icon: null_mut(),
            foot: later.as_ptr(),
            callback: in_front as Ptr,
            data: 0,
            width: 0,
        };
        let result = std::mem::transmute::<Ptr, Show>(show)(&d, &mut pressed, null_mut(), &mut ticked);
        if !icon.is_null() {
            DestroyIcon(icon);
        }
        result
    };
    let answer = match (shown >= 0, pressed) {
        (false, _) | (_, 102) => Answer::Windows,
        (_, 101) => Answer::Hikyaku,
        _ => return Answer::Nobody,
    };
    if shown >= 0 && ticked != 0 {
        remember("Way", if answer == Answer::Hikyaku { "hikyaku" } else { "windows" });
    }
    answer
}
/// After a drag the other program's window is in front.
unsafe extern "system" fn in_front(window: Ptr, message: u32, _: usize, _: isize, _: isize) -> Hr {
    if message == 0 {
        // SAFETY: the question's own window.
        unsafe { SetForegroundWindow(window) };
    }
    S_OK
}

/// Starts Hikyaku with a request. The names go into a file: a command line has no room for many.
fn start(what: &str, target: &Path, files: &[PathBuf]) -> bool {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let (Some(exe), Some(folder)) = (program(), known(&LOCAL).map(|l| l.join(r"Hikyaku\Requests"))) else {
        note("start: no program or no folder", &[program().is_some() as i64]);
        return false;
    };
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let request = folder.join(format!("{stamp:x}-{}-{}.request", std::process::id(), NEXT.fetch_add(1, SeqCst)));
    let mut b = vec![];
    for part in [std::ffi::OsStr::new(what), target.as_os_str()].into_iter().chain(files.iter().map(|f| f.as_os_str())) {
        b.extend(part.encode_wide().chain([0]).flat_map(u16::to_le_bytes));
    }
    let written = std::fs::create_dir_all(&folder).and_then(|_| std::fs::write(&request, b));
    let mut line = wide(format!("\"{}\" --request \"{}\"", exe.display(), request.display()));
    let startup = Startup { size: size_of::<Startup>() as u32, texts: [null(); 3], numbers: [0; 8], show: 0, more: 0, rest: null_mut(), pipes: [null_mut(); 3] };
    let mut started = Started { process: null_mut(), thread: null_mut(), ids: [0; 2] };
    // SAFETY: zero-terminated texts and our own structures. The handles are closed once.
    let good = written.is_ok()
        && unsafe {
            CreateProcessW(wide(&exe).as_ptr(), line.as_mut_ptr(), null_mut(), null_mut(), 0, 0, null_mut(), null(), &startup, &mut started) != 0
        };
    // SAFETY: only reads a number of this thread.
    let error = if good { 0 } else { unsafe { GetLastError() } };
    let unwritten = written.as_ref().err().map_or(0, |e| e.raw_os_error().unwrap_or(-1));
    note("start: written, started, error of writing, Windows' error, number of the program", &[written.is_ok() as i64, good as i64, unwritten as i64, error as i64, started.ids[0] as i64]);
    if good {
        // SAFETY: as above.
        unsafe {
            CloseHandle(started.thread);
            CloseHandle(started.process);
        }
    } else {
        let _ = std::fs::remove_file(&request);
    }
    good
}

// ------------------------------------------------------------ the object Explorer talks to

/// One object with two faces: a pointer to `init` is IShellExtInit, one to `menu` IContextMenu.
#[repr(C)]
struct Object {
    init: *const InitTable,
    menu: *const MenuTable,
    refs: AtomicU32,
    drop: bool,
    target: RefCell<PathBuf>,
    files: RefCell<Vec<PathBuf>>,
    /// What the items of the menu stand for.
    items: RefCell<Vec<&'static str>>,
    /// One of them was chosen.
    done: Cell<bool>,
    /// What is being pasted, held until the drop is over.
    data: Cell<Ptr>,
}
impl Drop for Object {
    fn drop(&mut self) {
        // SAFETY: held once in `initialize`.
        unsafe { let_go(self.data.replace(null_mut())) };
    }
}
unsafe fn method<T: Copy>(object: Ptr, at: usize) -> T {
    const { assert!(size_of::<T>() == size_of::<usize>()) };
    unsafe { std::mem::transmute_copy(&*(*(object as *const *const usize)).add(at)) }
}
unsafe fn let_go(object: Ptr) {
    if !object.is_null() {
        unsafe { method::<Count>(object, 2)(object) };
    }
}
type Ask = unsafe extern "system" fn(Ptr, *const Guid, *mut Ptr) -> Hr;
type Count = unsafe extern "system" fn(Ptr) -> u32;
#[repr(C)]
struct InitTable(Ask, Count, Count, unsafe extern "system" fn(Ptr, *const c_void, Ptr, isize) -> Hr);
#[repr(C)]
struct MenuTable(
    Ask,
    Count,
    Count,
    unsafe extern "system" fn(Ptr, Ptr, u32, u32, u32, u32) -> Hr,
    unsafe extern "system" fn(Ptr, *const Invoke) -> Hr,
    unsafe extern "system" fn(Ptr, usize, u32, *mut u32, *mut u8, u32) -> Hr,
);
static INIT: InitTable = InitTable(init_ask, init_add, init_release, initialize);
static MENU_TABLE: MenuTable = MenuTable(menu_ask, menu_add, menu_release, query, invoke, describe);
/// Objects and locks alive: Windows may let go of this at 0.
static ALIVE: AtomicIsize = AtomicIsize::new(0);

/// A mistake in here must never end Explorer.
fn guarded(or: Hr, f: impl FnOnce() -> Hr) -> Hr {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| {
        let _ = catch_unwind(|| note("a mistake of our own", &[]));
        or
    })
}
unsafe fn from_menu(p: Ptr) -> *mut Object {
    unsafe { p.byte_sub(std::mem::offset_of!(Object, menu)).cast() }
}
unsafe fn face(o: *mut Object, id: *const Guid, to: *mut Ptr) -> Hr {
    if to.is_null() || id.is_null() {
        return E_POINTER;
    }
    unsafe {
        *to = match *id {
            IUNKNOWN | ISHELLEXTINIT => o.cast(),
            ICONTEXTMENU => (&raw mut (*o).menu).cast(),
            _ => {
                *to = null_mut();
                return E_NOINTERFACE;
            }
        };
        add(o);
    }
    S_OK
}
unsafe fn add(o: *mut Object) -> u32 {
    unsafe { (*o).refs.fetch_add(1, SeqCst) + 1 }
}
unsafe fn release(o: *mut Object) -> u32 {
    unsafe {
        let left = (*o).refs.fetch_sub(1, SeqCst) - 1;
        if left == 0 {
            drop(Box::from_raw(o));
            ALIVE.fetch_sub(1, SeqCst);
        }
        left
    }
}
unsafe extern "system" fn init_ask(p: Ptr, id: *const Guid, to: *mut Ptr) -> Hr {
    unsafe { face(p.cast(), id, to) }
}
unsafe extern "system" fn init_add(p: Ptr) -> u32 {
    unsafe { add(p.cast()) }
}
unsafe extern "system" fn init_release(p: Ptr) -> u32 {
    unsafe { release(p.cast()) }
}
unsafe extern "system" fn menu_ask(p: Ptr, id: *const Guid, to: *mut Ptr) -> Hr {
    unsafe { face(from_menu(p), id, to) }
}
unsafe extern "system" fn menu_add(p: Ptr) -> u32 {
    unsafe { add(from_menu(p)) }
}
unsafe extern "system" fn menu_release(p: Ptr) -> u32 {
    unsafe { release(from_menu(p)) }
}

unsafe extern "system" fn initialize(p: Ptr, folder: *const c_void, data: Ptr, _: isize) -> Hr {
    guarded(E_FAIL, || unsafe {
        let o = &*(p as *const Object);
        let mut b = vec![0u16; 32768];
        let place = !folder.is_null() && SHGetPathFromIDListEx(folder, b.as_mut_ptr(), 32768, 0) != 0;
        *o.target.borrow_mut() = if place { from_wide(&b) } else { PathBuf::new() };
        *o.files.borrow_mut() = files_of(data).unwrap_or_default();
        o.items.borrow_mut().clear();
        o.done.set(false);
        if !data.is_null() {
            method::<Count>(data, 1)(data);
        }
        let_go(o.data.replace(data));
        S_OK
    })
}
/// Which of Windows' own choices is the one that would happen now. Explorer worked it out from the drives, from
/// Shift and Ctrl and from what was cut or copied.
fn kind_of(id: u32) -> Option<Kind> {
    match id {
        1 => Some(Kind::Copy),
        2 => Some(Kind::Move),
        _ => None,
    }
}
unsafe extern "system" fn query(p: Ptr, menu: Ptr, at: u32, first: u32, last: u32, flags: u32) -> Hr {
    const DEFAULT_ONLY: u32 = 1;
    const BY_POSITION: u32 = 0x400;
    // The result is how many items were added. None: Windows goes on as always.
    guarded(0, || unsafe {
        let o = &*from_menu(p);
        let only = flags & DEFAULT_ONLY != 0;
        let (files, target) = (o.files.borrow(), o.target.borrow());
        let default = if o.drop { GetMenuDefaultItem(menu, 0, 0) } else { 0 };
        if o.drop {
            note("paste: flags, first, last, Windows' choice, files", &[flags as i64, first as i64, last as i64, default as i32 as i64, files.len() as i64]);
        }
        if (!o.drop && only) || last < first || last - first < 2 || program().is_none() {
            return 0;
        }
        let mut items = vec![];
        // Asked again about the same: the same answer, and no second question. A "no" takes no earlier "yes" back, or
        // Windows could come with an item nobody knows any more, and nothing at all would happen.
        let again = o.drop && !o.items.borrow().is_empty();
        if again {
            if default >= first && default <= last {
                note("paste: asked again, our item is there", &[]);
                return 0;
            }
            items.clone_from(&o.items.borrow());
        } else if o.drop {
            let Some(kind) = kind_of(default) else {
                note("paste: Windows' choice isn't copying or moving", &[default as i32 as i64]);
                return 0;
            };
            let way = setting("Way").unwrap_or_default();
            if !matches!(way.as_str(), "ask" | "hikyaku") {
                note("paste: Windows is chosen", &[]);
                return 0;
            }
            // Dragging is Windows' own: nothing says which button of the mouse it was, and with the right one Windows
            // shows its menu. Pasting offers one choice only, and says what was meant when it was copied or cut.
            let choices = (0..GetMenuItemCount(menu)).filter(|&i| matches!(GetMenuItemID(menu, i), 1..=3)).count();
            let (meant, dragged) = (number(o.data.get(), "Preferred DropEffect"), number(o.data.get(), "InShellDragLoop"));
            let begin = Instant::now();
            let why = if choices != 1 || meant.is_none() || dragged.is_some() { 30 } else { in_time(kind, &files, &target) };
            let number_of = |n: Option<u32>| n.map_or(-1, |n| n as i64);
            note("paste: choices, meant, dragged, why Windows does it (0: Hikyaku does), ms", &[choices as i64, number_of(meant), number_of(dragged), why, begin.elapsed().as_millis() as i64]);
            if why != 0 {
                return 0;
            }
            let answer = if way == "ask" { ask(kind, &files, &target) } else { Answer::Hikyaku };
            items.push(match (answer, kind) {
                (Answer::Windows, _) => return 0,
                (Answer::Nobody, _) => "nothing",
                (_, Kind::Copy) => "copy",
                (_, Kind::Move) => "move",
            });
        } else if setting("Menu").as_deref() == Some("1") {
            // Only the names: asking a slow drive would keep the menu waiting.
            let here = |p: &Path| letter(p);
            if files.is_empty() {
                if here(&target) && IsClipboardFormatAvailable(15) != 0 {
                    items.push("paste");
                }
            } else if files.len() <= MOST && files.iter().all(|f| f.file_name().is_some() && here(f)) {
                items.extend(["copy to", "move to"]);
            }
        }
        o.items.borrow_mut().clear();
        for (i, item) in items.iter().enumerate() {
            let label = match *item {
                "paste" => text("Paste"),
                "copy to" => text("Copy"),
                "move to" => text("Move"),
                _ => "Hikyaku".into(),
            };
            if InsertMenuW(menu, at + i as u32, BY_POSITION, (first + i as u32) as usize, wide(label).as_ptr()) == 0 {
                return i as Hr;
            }
            o.items.borrow_mut().push(item);
        }
        if o.drop && SetMenuDefaultItem(menu, first, 0) == 0 {
            // It stays Windows' choice. The item is known all the same, should Windows come with it.
            note("paste: our item isn't the choice", &[GetLastError() as i64]);
        }
        if o.drop {
            note("paste: our item is in, chosen now", &[items.len() as i64, GetMenuDefaultItem(menu, 0, 0) as i32 as i64]);
        }
        items.len() as Hr
    })
}
unsafe extern "system" fn invoke(p: Ptr, what: *const Invoke) -> Hr {
    guarded(E_FAIL, || unsafe {
        let o = &*from_menu(p);
        // A number, or a text for programs that call it by a name. It has none.
        let verb = (*what).verb as usize;
        let known = o.items.borrow().len();
        let item = (verb >> 16 == 0).then(|| o.items.borrow().get(verb).copied()).flatten();
        note("chosen: of a paste, number or -1 for a name, known items, one of them, done before", &[o.drop as i64, if verb >> 16 == 0 { verb as i64 } else { -1 }, known as i64, item.is_some() as i64, o.done.get() as i64]);
        let failed = || {
            // A test shows nobody a window.
            #[cfg(not(test))]
            MessageBoxW((*what).window, wide(text("Failed")).as_ptr(), wide("Hikyaku").as_ptr(), 0x30);
        };
        let Some(item) = item else {
            // Windows counts on us and does nothing itself. Then nobody may be left without a word.
            if o.drop && verb >> 16 == 0 && !o.done.get() {
                failed();
            }
            return E_FAIL;
        };
        // Once is enough, whoever calls again.
        o.items.borrow_mut().clear();
        o.done.set(true);
        if item != "nothing" && !start(item, &o.target.borrow(), &o.files.borrow()) {
            failed();
        }
        S_OK
    })
}
unsafe extern "system" fn describe(_: Ptr, _: usize, _: u32, _: *mut u32, _: *mut u8, _: u32) -> Hr {
    E_NOTIMPL
}

// ------------------------------------------------------------ the factory, and what Windows calls

#[repr(C)]
struct FactoryTable(
    Ask,
    Count,
    Count,
    unsafe extern "system" fn(Ptr, Ptr, *const Guid, *mut Ptr) -> Hr,
    unsafe extern "system" fn(Ptr, i32) -> Hr,
);
#[repr(C)]
struct Factory(*const FactoryTable, bool);
// SAFETY: never changed.
unsafe impl Sync for Factory {}
static FACTORY: FactoryTable = FactoryTable(factory_ask, factory_count, factory_count, create, lock);
/// Always there, so they aren't counted.
static FOR_DROPS: Factory = Factory(&FACTORY, true);
static FOR_MENUS: Factory = Factory(&FACTORY, false);

unsafe extern "system" fn factory_ask(p: Ptr, id: *const Guid, to: *mut Ptr) -> Hr {
    if to.is_null() || id.is_null() {
        return E_POINTER;
    }
    unsafe {
        let known = matches!(*id, IUNKNOWN | ICLASSFACTORY);
        *to = if known { p } else { null_mut() };
        if known { S_OK } else { E_NOINTERFACE }
    }
}
unsafe extern "system" fn factory_count(_: Ptr) -> u32 {
    1
}
unsafe extern "system" fn create(p: Ptr, outer: Ptr, id: *const Guid, to: *mut Ptr) -> Hr {
    if to.is_null() {
        return E_POINTER;
    }
    unsafe {
        *to = null_mut();
        if !outer.is_null() {
            return CLASS_E_NOAGGREGATION;
        }
        ALIVE.fetch_add(1, SeqCst);
        let o = Box::into_raw(Box::new(Object {
            init: &INIT,
            menu: &MENU_TABLE,
            refs: AtomicU32::new(1),
            drop: (*(p as *const Factory)).1,
            target: RefCell::default(),
            files: RefCell::default(),
            items: RefCell::default(),
            done: Cell::new(false),
            data: Cell::new(null_mut()),
        }));
        let r = face(o, id, to);
        release(o);
        r
    }
}
unsafe extern "system" fn lock(_: Ptr, on: i32) -> Hr {
    ALIVE.fetch_add(if on != 0 { 1 } else { -1 }, SeqCst);
    S_OK
}
/// # Safety
/// Called by Windows.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(class: *const Guid, id: *const Guid, to: *mut Ptr) -> Hr {
    if to.is_null() || class.is_null() {
        return E_POINTER;
    }
    unsafe {
        *to = null_mut();
        // Other programs have folders in them too, to open and save files. Only Explorer is meant.
        if !cfg!(test) && !in_explorer() {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let factory = match *class {
            DROP => &FOR_DROPS,
            MENU => &FOR_MENUS,
            _ => return CLASS_E_CLASSNOTAVAILABLE,
        };
        factory_ask((&raw const *factory).cast_mut().cast(), id, to)
    }
}
fn in_explorer() -> bool {
    std::env::current_exe().is_ok_and(|e| e.file_name().is_some_and(|n| n.eq_ignore_ascii_case("explorer.exe")))
}
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> Hr {
    if ALIVE.load(SeqCst) == 0 { S_OK } else { S_FALSE }
}
/// # Safety
/// Called by Windows.
#[cfg(not(test))]
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(module: Ptr, why: u32, _: Ptr) -> i32 {
    if why == 1 {
        // SAFETY: our own module, just loaded.
        unsafe { DisableThreadLibraryCalls(module) };
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Counting what is alive goes for the whole program: one such test at a time.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    /// Drives D and E, a folder for temporary files, and a link.
    struct Made;
    impl Pc for Made {
        fn drive(&self, path: &Path) -> Option<PathBuf> {
            let p = path.to_str()?;
            // As Windows says it: a link is on the drive it leads to.
            if p.ends_with("link to E") {
                return Some(r"E:\".into());
            }
            matches!(p.get(..3)?, r"C:\" | r"D:\" | r"E:\").then(|| p[..3].into())
        }
        fn plain(&self, path: &Path) -> bool {
            !path.to_string_lossy().contains("link") && !path.to_string_lossy().contains("online")
        }
        fn link(&self, path: &Path) -> bool {
            path.to_string_lossy().contains("link")
        }
        fn desktop(&self) -> Option<PathBuf> {
            Some(r"C:\Me\Desktop".into())
        }
        fn temporary(&self) -> PathBuf {
            r"C:\Me\Temp".into()
        }
    }
    fn asked(kind: Kind, files: &[&str], target: &str) -> bool {
        let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
        why_not(&Dropped { kind, files: &files, target: Path::new(target) }, &Made) == 0
    }
    #[test]
    fn ordinary_files_are_for_hikyaku() {
        assert!(asked(Kind::Copy, &[r"D:\a\b.txt", r"D:\a\folder"], r"E:\to"));
        assert!(asked(Kind::Copy, &[r"D:\a\b.txt"], r"D:\to"));
        assert!(asked(Kind::Copy, &[r"C:\Me\Desktop\b.txt"], r"E:\"));
        assert!(asked(Kind::Move, &[r"D:\a\b.txt"], r"E:\to"));
        assert!(asked(Kind::Copy, &[r"D:\a"], r"D:\ab"));
        // A link among others, wherever it is.
        assert!(asked(Kind::Move, &[r"D:\a\link", r"D:\a\b.txt"], r"E:\to"));
        assert!(asked(Kind::Move, &[r"D:\a\b.txt", r"D:\a\link"], r"E:\to"));
        assert!(asked(Kind::Move, &[r"D:\a\b.txt", r"D:\a\online"], r"E:\to"));
        assert!(asked(Kind::Move, &[r"D:\a\b.txt", r"D:\a\link to E"], r"E:\to"));
        assert!(asked(Kind::Move, &[r"D:\a\link to E"], r"E:\to"));
    }
    #[test]
    fn everything_else_is_for_windows() {
        for (kind, files, target) in [
            (Kind::Move, vec![r"D:\a\b.txt"], r"D:\to"),
            (Kind::Copy, vec![r"D:\a\b.txt"], r"d:\A"),
            (Kind::Copy, vec![r"D:\a"], r"D:\a\inside"),
            (Kind::Copy, vec![r"D:\a"], r"D:\a"),
            (Kind::Copy, vec![r"D:\"], r"E:\to"),
            (Kind::Copy, vec![r"\\server\share\b.txt"], r"E:\to"),
            (Kind::Copy, vec![r"D:\a\b.txt"], r"\\server\share"),
            (Kind::Copy, vec![r"D:\a\b.txt"], r"C:\Me\Desktop"),
            (Kind::Copy, vec![r"D:\a\b.txt"], ""),
            (Kind::Copy, vec![], r"E:\to"),
            (Kind::Copy, vec![r"C:\Me\Temp\7z\b.txt"], r"E:\to"),
            (Kind::Copy, vec![r"D:\a\online"], r"E:\to"),
            (Kind::Copy, vec![r"D:\a\b.txt"], r"E:\link"),
            (Kind::Copy, vec![r"D:\a\b.txt", r"\\server\share\b.txt"], r"E:\to"),
            (Kind::Move, vec![r"D:\a\b.txt", r"E:\c.txt"], r"E:\to"),
        ] {
            assert!(!asked(kind, &files, target), "{kind:?} {files:?} {target}");
        }
        assert_eq!([0, 1, 2, 3, u32::MAX].map(kind_of), [None, Some(Kind::Copy), Some(Kind::Move), None, None]);
    }
    /// Explorer's own way through it: a factory, an object with both faces, and nothing left at the end.
    #[test]
    fn it_answers_and_lets_go() {
        let _one = ONE.lock();
        unsafe {
            let (mut factory, mut init, mut menu, mut none) = (null_mut(), null_mut(), null_mut(), null_mut());
            assert_eq!(DllGetClassObject(&ICONTEXTMENU, &ICLASSFACTORY, &mut factory), CLASS_E_CLASSNOTAVAILABLE);
            assert_eq!(DllGetClassObject(&DROP, &ICLASSFACTORY, &mut factory), S_OK);
            assert_eq!(create(factory, null_mut(), &ISHELLEXTINIT, &mut init), S_OK);
            assert_eq!(DllCanUnloadNow(), S_FALSE);
            assert_eq!(init_ask(init, &ICONTEXTMENU, &mut menu), S_OK);
            assert_eq!(menu_ask(menu, &DROP, &mut none), E_NOINTERFACE);
            assert!(none.is_null());
            let mut same = null_mut();
            assert_eq!(menu_ask(menu, &IUNKNOWN, &mut same), S_OK);
            assert_eq!(same, init);
            // Nothing dropped, nowhere, and no menu: Windows goes on as always.
            assert_eq!(initialize(init, null(), null_mut(), 0), S_OK);
            assert_eq!(query(menu, null_mut(), 0, 1, 100, 0), 0);
            let mut call: Invoke = std::mem::zeroed();
            assert_eq!(invoke(menu, &call), E_FAIL);
            call.verb = c"copy".as_ptr().cast();
            assert_eq!(invoke(menu, &call), E_FAIL);
            for p in [menu, same] {
                assert!(init_release(if p == menu { init } else { p }) > 0);
            }
            assert_eq!(init_release(init), 0);
            assert_eq!(DllCanUnloadNow(), S_OK);
        }
    }
    /// Windows may ask twice about one paste. The second time must not lose what was offered the first time.
    #[test]
    fn asked_twice_the_offer_stays() {
        let _one = ONE.lock();
        #[link(name = "user32")]
        unsafe extern "system" {
            fn CreatePopupMenu() -> Ptr;
            fn DestroyMenu(menu: Ptr) -> i32;
        }
        unsafe {
            let (mut factory, mut init, mut face) = (null_mut(), null_mut(), null_mut());
            assert_eq!(DllGetClassObject(&DROP, &ICLASSFACTORY, &mut factory), S_OK);
            assert_eq!(create(factory, null_mut(), &ISHELLEXTINIT, &mut init), S_OK);
            assert_eq!(init_ask(init, &ICONTEXTMENU, &mut face), S_OK);
            let o = &*from_menu(face);
            let menu = CreatePopupMenu();
            o.items.borrow_mut().push("nothing");
            // The menu is new: the item comes in again, and is the choice.
            assert_eq!(query(face, menu, 0, 100, 200, 1), 1);
            assert_eq!(GetMenuDefaultItem(menu, 0, 0), 100);
            // It is in there already: no second one.
            assert_eq!(query(face, menu, 0, 100, 200, 1), 0);
            assert_eq!(GetMenuItemCount(menu), 1);
            let mut call: Invoke = std::mem::zeroed();
            assert_eq!(invoke(face, &call), S_OK);
            // Only once, and a number nobody gave out is refused.
            assert_eq!(invoke(face, &call), E_FAIL);
            call.verb = 7 as *const u8;
            assert_eq!(invoke(face, &call), E_FAIL);
            DestroyMenu(menu);
            init_release(init);
            init_release(init);
        }
    }
    #[test]
    fn both_names_of_the_parts_are_the_same() {
        for (id, text) in [(DROP, DROP_ID), (MENU, MENU_ID)] {
            let Guid(a, b, c, d) = id;
            let hex: String = d.iter().map(|x| format!("{x:02X}")).collect();
            assert_eq!(text, format!("{{{a:08X}-{b:04X}-{c:04X}-{}-{}}}", &hex[..4], &hex[4..]));
        }
    }
}
