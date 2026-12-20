use std::{
    path::PathBuf,
    ptr::null_mut,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::HWND,
    System::{DataExchange::*, Memory::*},
    UI::{Input::KeyboardAndMouse::*, Shell::DragQueryFileW, WindowsAndMessaging::*},
};
unsafe extern "C" {
    fn explorer_focus() -> HWND;
    fn explorer_path(hwnd: HWND, p: *mut u16) -> bool;
    fn desktop_path(hwnd: HWND, p: *mut u16) -> bool;
    fn explorer_paste(hwnd: HWND, path: *const u16) -> bool;
}
#[derive(Debug, Clone)]
pub struct Paste {
    pub files: Vec<PathBuf>,
    pub target: PathBuf,
    pub cut: bool,
    hwnd: usize,
    seq: u32,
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
        let seq = GetClipboardSequenceNumber();
        let h = GetClipboardData(15);
        if h.is_null() {
            return None;
        }
        let mut files = vec![];
        for i in 0..DragQueryFileW(h, u32::MAX, null_mut(), 0) {
            let mut b = vec![0; DragQueryFileW(h, i, null_mut(), 0) as usize + 1];
            if DragQueryFileW(h, i, b.as_mut_ptr(), b.len() as u32) == 0 {
                return None;
            }
            files.push(PathBuf::from(String::from_utf16(&b[..b.len() - 1]).ok()?))
        }
        let name = "Preferred DropEffect\0".encode_utf16().collect::<Vec<_>>();
        let effect = GetClipboardData(RegisterClipboardFormatW(name.as_ptr()));
        let mut cut = false;
        if !effect.is_null() && GlobalSize(effect) >= 4 {
            let ptr = GlobalLock(effect);
            if !ptr.is_null() {
                cut = ptr.cast::<u32>().read_unaligned() == 2;
                GlobalUnlock(effect);
            }
        }
        if files.is_empty() {
            return None;
        }
        Some(Paste {
            files,
            target: PathBuf::new(),
            cut,
            hwnd: 0,
            seq,
        })
    }
}
fn location(hwnd: HWND) -> Option<PathBuf> {
    let mut b = vec![0; 32768];
    if !unsafe { desktop_path(hwnd, b.as_mut_ptr()) || explorer_path(hwnd, b.as_mut_ptr()) } {
        return None;
    }
    let p = PathBuf::from(String::from_utf16(&b[..b.iter().position(|v| *v == 0)?]).ok()?);
    p.is_dir().then_some(p)
}
pub fn fallback(p: &Paste) -> bool {
    let hwnd = p.hwnd as HWND;
    use std::os::windows::ffi::OsStrExt;
    let path: Vec<u16> = p.target.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        location(hwnd).as_ref() == Some(&p.target)
            && GetClipboardSequenceNumber() == p.seq
            && explorer_paste(hwnd, path.as_ptr())
    }
}
pub fn listen(
    enabled: Arc<AtomicBool>,
    busy: Arc<AtomicBool>,
    send: impl Fn(Result<Paste, String>) + Send + 'static,
) {
    thread::spawn(move || unsafe {
        let mut active = false;
        let mut warned = false;
        loop {
            let mut msg = MSG::default();
            if PeekMessageW(&mut msg, null_mut(), WM_HOTKEY, WM_HOTKEY, PM_REMOVE) != 0 {
                UnregisterHotKey(null_mut(), 1);
                active = false;
                let hwnd = explorer_focus();
                if !hwnd.is_null() {
                    if let (Some(mut p), Some(dest)) = (clipboard(), location(hwnd)) {
                        p.hwnd = hwnd as usize;
                        p.target = dest;
                        busy.store(true, Relaxed);
                        send(Ok(p));
                    } else {
                        send(Err(
                            "Could not resolve this folder. Use Explorer’s Paste menu.".into(),
                        ))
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
                    send(Err("Ctrl+V is already registered by another app.".into()));
                    warned = true;
                }
            } else if !want && active {
                UnregisterHotKey(null_mut(), 1);
                active = false
            }
            thread::sleep(Duration::from_millis(if enabled.load(Relaxed) {
                55
            } else {
                350
            }));
        }
    });
}
