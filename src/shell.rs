use std::{
    path::PathBuf,
    ptr::null_mut,
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        Arc,
    },
    thread,
};
use windows_sys::Win32::{
    Foundation::HWND,
    System::{DataExchange::*, Memory::*},
    UI::{
        Accessibility::*, Input::KeyboardAndMouse::*, Shell::DragQueryFileW, WindowsAndMessaging::*,
    },
};

#[cfg(test)]
mod tests {
    use super::*;
    // An in-memory DROPFILES payload exercises the same Windows parser as a
    // real Explorer multi-selection, without replacing the desktop clipboard.
    fn selection(paths: &[&str]) -> Option<Vec<PathBuf>> {
        let mut payload: Vec<u16> = vec![0; 10];
        payload[0] = 20;
        payload[8] = 1;
        for p in paths {
            payload.extend(p.encode_utf16().chain([0]));
        }
        payload.extend([0, 0]);
        unsafe {
            let h = GlobalAlloc(GMEM_MOVEABLE, payload.len() * 2);
            assert!(!h.is_null());
            let ptr = GlobalLock(h);
            assert!(!ptr.is_null());
            std::ptr::copy_nonoverlapping(payload.as_ptr(), ptr.cast(), payload.len());
            GlobalUnlock(h);
            let paths = drop_paths(h);
            windows_sys::Win32::Foundation::GlobalFree(h);
            paths
        }
    }
    #[test]
    fn explorer_selection() {
        let paths = [
            r"D:\Test folder\飛脚.txt",
            r"\\share\test\資料",
            r"C:\data\space here.bin",
        ];
        assert_eq!(selection(&paths).unwrap(), paths.map(PathBuf::from));
        assert!(selection(&["relative.txt"]).is_none());
        assert!(selection(&[]).is_none());
    }
    #[test]
    #[ignore = "requires a focused Explorer fixture tab and HIKYAKU_TEST_VIEW"]
    fn focused_folder() {
        let expected = PathBuf::from(std::env::var_os("HIKYAKU_TEST_VIEW").unwrap());
        assert!(expected
            .canonicalize()
            .unwrap()
            .starts_with(std::path::Path::new("local").canonicalize().unwrap()));
        let frame = unsafe { explorer_focus() };
        assert!(!frame.is_null(), "Focus the test file pane");
        let pane = unsafe { explorer_view(frame) };
        assert!(!pane.is_null(), "Missing Shell view");
        let path = location(frame, pane).expect("Could not resolve focused Shell view");
        assert!(path == expected, "Resolved another folder");
        assert_eq!(unsafe { explorer_view(frame) }, pane);
    }
    #[test]
    fn cut_intent_needs_an_explicit_move_effect() {
        use hikyaku::transfer::{Conflict, Job, Mode};
        let files = selection(&[r"D:\Trial\input\02-cut.txt"]).unwrap();
        let job = Job {
            sources: files.clone(),
            destination: r"D:\Trial\output".into(),
            mode: Mode::Move,
            conflict: Conflict::Ask,
            algorithm: "BLAKE3".into(),
            workers: 0,
            expected: String::new(),
            originals: Default::default(),
        };
        // No clipboard mutation, filesystem I/O or transfer dispatch.
        for flags in [0, 1, 2, 3, 4, 5, 6, 7, u32::MAX] {
            let mut request = Paste::selection(files.clone(), flags, 10);
            request.target = job.destination.clone();
            assert_eq!(request.copy, matches!(flags, 1 | 5));
            assert_eq!(request.cut, flags == 2);
            assert_eq!(matches_job(&request, &job), flags == 2);
            assert!(!matches_view(&request, Some(&job.destination), 11));
            assert!(!matches_view(&request, None, 10));
        }
    }
    #[test]
    fn reject_stale_selection() {
        let p = Paste {
            files: vec!["C:\\a".into()],
            target: "D:\\out".into(),
            cut: true,
            copy: false,
            hwnd: 0,
            pane: 0,
            seq: 8,
        };
        assert!(matches_view(&p, Some(&p.target), 8));
        assert!(!matches_view(&p, Some(&p.target), 9));
        assert!(!matches_view(&p, None, 8));
        assert!(!matches_view(&p, Some(&PathBuf::from("D:\\other tab")), 8));
        use hikyaku::transfer::{Conflict, Job, Mode};
        let mut job = Job {
            sources: p.files.clone(),
            destination: p.target.clone(),
            mode: Mode::Move,
            conflict: Conflict::Ask,
            algorithm: "BLAKE3".into(),
            workers: 0,
            expected: String::new(),
            originals: Default::default(),
        };
        assert!(matches_job(&p, &job));
        job.mode = Mode::Copy;
        assert!(!matches_job(&p, &job));
        let copy = Paste {
            copy: true,
            cut: false,
            ..p
        };
        assert!(matches_job(&copy, &job));
        job.algorithm = "Off".into();
        assert!(!matches_job(&copy, &job));
        job.algorithm = "BLAKE3".into();
        job.sources.push("other".into());
        assert!(!matches_job(&copy, &job));
    }
}
unsafe extern "C" {
    fn explorer_focus() -> HWND;
    fn explorer_view(hwnd: HWND) -> HWND;
    fn explorer_path(hwnd: HWND, pane: HWND, p: *mut u16) -> bool;
    fn desktop_path(hwnd: HWND, p: *mut u16) -> bool;
    fn explorer_paste(hwnd: HWND, path: *const u16) -> bool;
}
#[derive(Debug, Clone)]
pub struct Paste {
    pub files: Vec<PathBuf>,
    pub target: PathBuf,
    pub cut: bool,
    pub copy: bool,
    hwnd: usize,
    pane: usize,
    seq: u32,
}

impl Paste {
    fn selection(files: Vec<PathBuf>, flags: u32, seq: u32) -> Self {
        Self {
            files,
            target: PathBuf::new(),
            cut: flags == 2,
            copy: matches!(flags, 1 | 5),
            hwnd: 0,
            pane: 0,
            seq,
        }
    }
}

pub fn clipboard() -> Option<Paste> {
    unsafe {
        if OpenClipboard(null_mut()) == 0 {
            return None;
        }
        struct Close;
        impl Drop for Close {
            fn drop(&mut self) {
                unsafe {
                    CloseClipboard();
                }
            }
        }
        let _guard = Close;
        let h = GetClipboardData(15);
        if h.is_null() {
            return None;
        }
        let files = drop_paths(h)?;
        let name = "Preferred DropEffect\0".encode_utf16().collect::<Vec<_>>();
        let effect = GetClipboardData(RegisterClipboardFormatW(name.as_ptr()));
        let mut flags = 0;
        if !effect.is_null() && GlobalSize(effect) >= 4 {
            let ptr = GlobalLock(effect);
            if !ptr.is_null() {
                flags = ptr.cast::<u32>().read_unaligned();
                GlobalUnlock(effect);
            }
        }
        let seq = GetClipboardSequenceNumber();
        Some(Paste::selection(files, flags, seq))
    }
}
/// The cut files are being moved now. Pasted once more, they would be asked for a second time.
pub fn forget_cut(files: &[PathBuf]) {
    if clipboard().is_some_and(|p| p.cut && p.files == files) {
        unsafe {
            if OpenClipboard(null_mut()) != 0 {
                EmptyClipboard();
                CloseClipboard();
            }
        }
    }
}
unsafe fn drop_paths(h: *mut std::ffi::c_void) -> Option<Vec<PathBuf>> {
    let mut files = Vec::new();
    for i in 0..unsafe { DragQueryFileW(h, u32::MAX, null_mut(), 0) } {
        let n = unsafe { DragQueryFileW(h, i, null_mut(), 0) };
        if n == 0 || n > 32767 {
            return None;
        }
        let mut b = vec![0; n as usize + 1];
        if unsafe { DragQueryFileW(h, i, b.as_mut_ptr(), n + 1) } != n {
            return None;
        }
        let path = PathBuf::from(String::from_utf16(&b[..n as usize]).ok()?);
        if !path.is_absolute() {
            return None;
        }
        files.push(path)
    }
    (!files.is_empty()).then_some(files)
}
fn matches_view(p: &Paste, view: Option<&PathBuf>, sequence: u32) -> bool {
    sequence != 0 && sequence == p.seq && view == Some(&p.target)
}
pub fn current(p: &Paste) -> bool {
    matches_view(
        p,
        location(p.hwnd as HWND, p.pane as HWND).as_ref(),
        unsafe { GetClipboardSequenceNumber() },
    )
}
pub fn matches_job(p: &Paste, job: &hikyaku::transfer::Job) -> bool {
    use hikyaku::transfer::{Conflict, Mode, Originals};
    p.files == job.sources
        && p.target == job.destination
        && matches!((&job.mode, p.cut), (Mode::Move, true) | (Mode::Copy, false))
        && job.algorithm == "BLAKE3"
        && matches!(job.conflict, Conflict::Ask | Conflict::Newer)
        && job.originals != Originals::Delete
}
/// Does nothing itself: being called wakes the loop in `listen`.
unsafe extern "system" fn changed(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
}
fn location(hwnd: HWND, pane: HWND) -> Option<PathBuf> {
    let mut b = vec![0; 32768];
    if !unsafe {
        if pane.is_null() {
            desktop_path(hwnd, b.as_mut_ptr())
        } else {
            explorer_path(hwnd, pane, b.as_mut_ptr())
        }
    } {
        return None;
    }
    let p = PathBuf::from(String::from_utf16(&b[..b.iter().position(|v| *v == 0)?]).ok()?);
    p.is_dir().then_some(p)
}
pub fn fallback(p: &Paste) -> bool {
    let hwnd = p.hwnd as HWND;
    use std::os::windows::ffi::OsStrExt;
    let path: Vec<u16> = p.target.as_os_str().encode_wide().chain([0]).collect();
    unsafe { current(p) && explorer_paste(hwnd, path.as_ptr()) }
}
pub fn listen(
    enabled: Arc<AtomicBool>,
    busy: Arc<AtomicBool>,
    send: impl Fn(Result<Paste, String>) + Send + 'static,
) {
    thread::spawn(move || unsafe {
        let mut active = false;
        let mut warned = false;
        // Another window or another part of Explorer is in front: give Ctrl+V
        // back at once, so that no other program ever misses it.
        for event in [EVENT_SYSTEM_FOREGROUND, EVENT_OBJECT_FOCUS] {
            SetWinEventHook(
                event,
                event,
                null_mut(),
                Some(changed),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
        }
        loop {
            let mut msg = MSG::default();
            if PeekMessageW(&mut msg, null_mut(), WM_HOTKEY, WM_HOTKEY, PM_REMOVE) != 0 {
                UnregisterHotKey(null_mut(), 1);
                active = false;
                let hwnd = explorer_focus();
                if !hwnd.is_null() && enabled.load(Relaxed) && !busy.load(Relaxed) {
                    let pane = explorer_view(hwnd);
                    if let (Some(mut p), Some(dest)) = (clipboard(), location(hwnd, pane)) {
                        p.pane = pane as usize;
                        p.hwnd = hwnd as usize;
                        p.target = dest;
                        if explorer_focus() == hwnd
                            && explorer_view(hwnd) == pane
                            && enabled.load(Relaxed)
                            && !busy.swap(true, Relaxed)
                        {
                            send(Ok(p));
                        }
                    } else {
                        send(Err(hikyaku::words::tr(
                            "Could not resolve this folder. Use Explorer’s Paste menu.",
                        )
                        .into()))
                    }
                }
            }
            let want = enabled.load(Relaxed)
                && !busy.load(Relaxed)
                && !explorer_focus().is_null()
                && IsClipboardFormatAvailable(15) != 0;
            if want && !active {
                active = RegisterHotKey(null_mut(), 1, MOD_CONTROL | MOD_NOREPEAT, 0x56) != 0;
                if !active && !warned {
                    send(Err(hikyaku::words::tr(
                        "Ctrl+V is already registered by another app.",
                    )
                    .into()));
                    warned = true;
                }
            } else if !want && active {
                UnregisterHotKey(null_mut(), 1);
                active = false
            }
            let wait = if enabled.load(Relaxed) { 55 } else { 350 };
            MsgWaitForMultipleObjects(0, null_mut(), 0, wait, QS_ALLINPUT);
        }
    });
}
