//! Update metadata only. No downloads or automatic installation.
use super::Msg;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    sync::{Mutex, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tao::event_loop::EventLoopProxy;
use winreg::RegKey;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const DAY: u64 = 86400;
const PREF: &str = "UpdatePreferences";
static PROXY: OnceLock<Mutex<EventLoopProxy<Msg>>> = OnceLock::new();
unsafe extern "C" {
    fn latest_release(dest: *mut u8, capacity: u32, length: *mut u32) -> u32;
    fn release_page() -> bool;
    fn listen_updates(enabled: bool, signal: extern "C" fn()) -> bool;
    fn show_update(version: *const u16) -> bool;
    fn dismiss_reminder();
}
// A null version is a labelled sample. It never consumes a real reminder.
pub fn preview() -> bool {
    unsafe { show_update(std::ptr::null()) }
}
extern "C" fn file_selection() {
    if let Some(proxy) = PROXY.get()
        && let Ok(proxy) = proxy.lock()
    {
        let _ = proxy.send_event(Msg::FileSelection);
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn version(s: &str) -> Option<[u32; 3]> {
    let mut parts = s.split('.');
    let mut result = [0; 3];
    for field in &mut result {
        let p = parts.next()?;
        if !p.bytes().all(|b| b.is_ascii_digit()) || p.len() > 1 && p.starts_with('0') {
            return None;
        }
        *field = p.parse().ok()?;
    }
    parts.next().is_none().then_some(result)
}
type Response = Result<String, &'static str>;
fn parse(status: u32, data: &[u8]) -> Response {
    match status {
        404 => return Ok(String::new()),
        403 | 429 => return Err("GitHub limited the request. Try again later."),
        200 => (),
        _ => return Err("Could not reach GitHub. Try again later."),
    }
    let invalid = "Unable to verify the release version.";
    let value: Value = serde_json::from_slice(data).map_err(|_| invalid)?;
    if value["draft"] != false || value["prerelease"] != false {
        return Err(invalid);
    }
    let tag = value["tag_name"].as_str().ok_or(invalid)?;
    let number = tag.strip_prefix('v').unwrap_or(tag);
    version(number).ok_or(invalid)?;
    Ok(number.into())
}
fn fetch() -> Response {
    let mut bytes = vec![0u8; 256 * 1024];
    let mut count = 0;
    let code = unsafe { latest_release(bytes.as_mut_ptr(), bytes.len() as u32, &mut count) };
    parse(code, &bytes[..count as usize])
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Preferences {
    automatic: bool,
    reminders: bool,
    checked: u64,
    attempted: u64,
    reminded: u64,
    latest: String,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            automatic: true,
            reminders: true,
            checked: 0,
            attempted: 0,
            reminded: 0,
            latest: String::new(),
        }
    }
}
impl Preferences {
    fn newer(&self) -> bool {
        version(&self.latest)
            .zip(version(VERSION))
            .is_some_and(|(a, b)| a > b)
    }
    fn should_check(&self, t: u64) -> bool {
        self.automatic && (t < self.attempted || t - self.attempted >= DAY)
    }
    fn reminder_current(&self, t: u64) -> bool {
        self.reminders
            && self.newer()
            && self.checked > 0
            && t.checked_sub(self.checked).is_some_and(|age| age < 7 * DAY)
    }
    fn should_remind(&self, t: u64) -> bool {
        self.reminder_current(t) && t.saturating_sub(self.reminded) >= DAY
    }
}
pub struct Updates {
    prefs: Preferences,
    busy: bool,
    error: Option<&'static str>,
    pub wake: Instant,
}
impl Updates {
    pub fn new(key: Option<&RegKey>, proxy: EventLoopProxy<Msg>) -> Self {
        let _ = PROXY.set(Mutex::new(proxy));
        let prefs = key
            .and_then(|k| k.get_value::<String, _>(PREF).ok())
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default();
        Self {
            prefs,
            busy: false,
            error: None,
            wake: Instant::now() + Duration::from_secs(3600),
        }
    }
    fn save(&mut self, key: Option<&RegKey>) {
        if key.is_none_or(|k| k.set_value(PREF, &json!(self.prefs).to_string()).is_err()) {
            self.error = Some("Could not save update settings for this Windows account.")
        }
    }
    pub fn state(&self) -> Value {
        let p = &self.prefs;
        json!({"updates":{"version":VERSION,"automatic":p.automatic,"reminders":p.reminders,
            "latest":p.latest,"newer":p.newer(),"checked":p.checked,"busy":self.busy,"error":self.error}})
    }
    pub fn handle(
        &mut self,
        cmd: &str,
        v: &Value,
        key: Option<&RegKey>,
        proxy: EventLoopProxy<Msg>,
    ) -> Value {
        // Repeated copy events on a busy desktop must not postpone the
        // scheduled release check indefinitely.
        if cmd == "tick" {
            self.wake = Instant::now() + Duration::from_secs(3600);
        }
        let t = now();
        match cmd {
            "prefs" => {
                self.prefs.automatic = v["automatic"] == true;
                self.prefs.reminders = v["reminders"] == true;
                self.save(key);
            }
            "releases" => {
                if !unsafe { release_page() } {
                    self.error = Some("Could not open your browser.")
                }
            }
            "file" if self.prefs.should_remind(t) => {
                let title: Vec<u16> = self.prefs.latest.encode_utf16().chain([0]).collect();
                if unsafe { show_update(title.as_ptr()) } {
                    self.prefs.reminded = t;
                    self.save(key);
                }
            }
            _ => (),
        }
        // Clipboard events never start a network request.
        if !self.busy
            && (cmd == "check" || matches!(cmd, "tick" | "prefs") && self.prefs.should_check(t))
        {
            self.error = None;
            self.busy = true;
            self.prefs.attempted = t;
            self.save(key);
            if std::thread::Builder::new()
                .spawn(move || {
                    let _ = proxy.send_event(Msg::Checked(fetch()));
                })
                .is_err()
            {
                self.busy = false;
                self.error = Some("Could not start update check.");
            }
        }
        self.arm();
        self.state()
    }
    fn arm(&mut self) {
        let t = now();
        // A reminder just shown is in cooldown. Disarm the clipboard
        // listener but keep that notice until dismissal or expiry.
        if !self.prefs.reminder_current(t) {
            unsafe { dismiss_reminder() };
        }
        if !unsafe { listen_updates(self.prefs.should_remind(t), file_selection) } {
            self.error = Some("File reminders are unavailable. Check manually in Settings.");
        }
    }
    pub fn finish(&mut self, result: Response, key: Option<&RegKey>) -> Value {
        self.busy = false;
        match result {
            Ok(number) => {
                self.prefs.latest = number;
                self.prefs.checked = now();
                self.error = None;
                self.save(key);
            }
            Err(e) => self.error = Some(e),
        }
        self.arm();
        self.state()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::{HWND, RECT},
        Graphics::Gdi::*,
        System::DataExchange::GetClipboardSequenceNumber,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    };
    static DESKTOP: Mutex<()> = Mutex::new(());
    unsafe extern "C" {
        fn prepare_update(monitor: HMONITOR, version: *const u16) -> HWND;
        fn test_update_sample(monitor: HMONITOR, dpi: u32) -> HWND;
    }
    fn check_layout(popup: HWND, monitor: HMONITOR) {
        check_scaled_layout(popup, monitor, unsafe { GetDpiForWindow(popup) } as i32);
    }
    fn check_scaled_layout(popup: HWND, monitor: HMONITOR, dpi: i32) {
        unsafe {
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            assert_ne!(GetMonitorInfoW(monitor, &mut info), 0);
            assert_ne!(
                GetWindowLongW(popup, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE,
                0
            );
            let mut r = RECT::default();
            assert_ne!(GetWindowRect(popup, &mut r), 0);
            let px = |n: i32| (n * dpi + 48) / 96;
            let work = info.rcWork;
            assert_eq!((r.right - r.left, r.bottom - r.top), (px(356), px(76)));
            assert_eq!(
                (work.right - r.right, work.bottom - r.bottom),
                (px(16), px(16))
            );
            println!(
                "Popup {} x {} at {} DPI. Working area {} x {}.",
                r.right - r.left,
                r.bottom - r.top,
                dpi,
                work.right - work.left,
                work.bottom - work.top
            );
        }
    }
    #[test]
    #[ignore = "requires a Windows desktop, uses hidden windows on every display"]
    fn monitor_layouts() {
        let _exclusive = DESKTOP.lock().unwrap();
        unsafe extern "system" fn collect(
            m: HMONITOR,
            _: HDC,
            _: *mut RECT,
            context: isize,
        ) -> i32 {
            unsafe {
                (*(context as *mut Vec<HMONITOR>)).push(m);
            }
            1
        }
        unsafe {
            let old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            assert!(!old.is_null());
            let seq = GetClipboardSequenceNumber();
            let mut monitors = Vec::<HMONITOR>::new();
            assert_ne!(
                EnumDisplayMonitors(
                    null_mut(),
                    null(),
                    Some(collect),
                    (&mut monitors as *mut Vec<HMONITOR>) as isize
                ),
                0
            );
            assert!(!monitors.is_empty());
            let foreground = GetForegroundWindow();
            for context in [
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
                DPI_AWARENESS_CONTEXT_UNAWARE,
            ] {
                assert!(!SetThreadDpiAwarenessContext(context).is_null());
                for &monitor in &monitors {
                    let popup = prepare_update(monitor, null());
                    assert!(!popup.is_null());
                    assert_eq!(IsWindowVisible(popup), 0);
                    check_layout(popup, monitor);
                    let mut rect = RECT::default();
                    assert_ne!(GetClientRect(popup, &mut rect), 0);
                    // Target the close button in our hidden preview only.
                    assert_eq!(
                        SendMessageW(popup, WM_MOUSEACTIVATE, 0, 0),
                        MA_NOACTIVATE as isize
                    );
                    SendMessageW(
                        popup,
                        WM_LBUTTONUP,
                        0,
                        (rect.right - 10) as isize | (16 << 16),
                    );
                    assert_eq!(IsWindow(popup), 0);
                    let version = windows_sys::w!("99.0.0");
                    let alert = prepare_update(monitor, version);
                    assert!(!alert.is_null() && IsWindowVisible(alert) == 0);
                    let mut updates = Updates {
                        prefs: Preferences {
                            checked: now(),
                            reminded: now(),
                            latest: "99.0.0".into(),
                            ..Default::default()
                        },
                        busy: false,
                        error: None,
                        wake: Instant::now(),
                    };
                    updates.arm();
                    assert_ne!(IsWindow(alert), 0, "cooldown closed its own notice");
                    updates.prefs.reminders = false;
                    updates.arm();
                    assert_eq!(IsWindow(alert), 0, "disabled notice remained open");
                    assert!(updates.error.is_none());
                    let sample = prepare_update(monitor, null());
                    assert!(!sample.is_null());
                    updates.arm();
                    assert_ne!(IsWindow(sample), 0, "manual sample was dismissed");
                    SendMessageW(sample, WM_RBUTTONUP, 0, 0);
                    assert_eq!(IsWindow(sample), 0);
                }
            }
            assert_eq!(GetForegroundWindow(), foreground);
            SetThreadDpiAwarenessContext(old);
            assert_eq!(GetClipboardSequenceNumber(), seq);
        }
    }
    #[test]
    #[ignore = "manual desktop test with two visible, labeled samples and a minimized native host"]
    fn minimized_samples() {
        use tao::platform::windows::{
            EventLoopBuilderExtWindows, WindowBuilderExtWindows, WindowExtWindows,
        };
        let _exclusive = DESKTOP.lock().unwrap();
        let event_loop = tao::event_loop::EventLoopBuilder::<Msg>::with_user_event()
            .with_any_thread(true)
            .build();
        unsafe {
            let prior = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            assert!(!prior.is_null());
            let seq = GetClipboardSequenceNumber();
            let foreground = GetForegroundWindow();
            let monitor = MonitorFromWindow(foreground, MONITOR_DEFAULTTOPRIMARY);
            let window = crate::window_builder()
                .with_visible(false)
                .with_focused(false)
                .with_focusable(false)
                .with_skip_taskbar(true)
                .build(&event_loop)
                .unwrap();
            let host = window.hwnd() as HWND;
            ShowWindow(host, SW_SHOWMINNOACTIVE);
            assert_ne!(IsIconic(host), 0);
            assert_eq!(GetForegroundWindow(), foreground);
            // Exercise the same file-selection event with reminders disabled.
            // The event is synthetic. No real clipboard selection or preferences change.
            let mut updates = Updates {
                prefs: Preferences {
                    latest: "99.0.0".into(),
                    reminders: false,
                    checked: now(),
                    ..Default::default()
                },
                busy: false,
                error: None,
                wake: Instant::now() + Duration::from_secs(3600),
            };
            let wake = updates.wake;
            updates.handle("file", &Value::Null, None, event_loop.create_proxy());
            assert_eq!(updates.wake, wake);
            assert_eq!(updates.prefs.reminded, 0);
            assert!(!updates.busy && updates.error.is_none());
            for dpi in [96, 144] {
                let start = Instant::now();
                let popup = test_update_sample(monitor, dpi);
                assert!(!popup.is_null() && IsWindowVisible(popup) != 0);
                assert!(test_update_sample(monitor, dpi).is_null());
                check_scaled_layout(popup, monitor, dpi as i32);
                assert_eq!(
                    SendMessageW(popup, WM_MOUSEACTIVATE, 0, 0),
                    MA_NOACTIVATE as isize
                );
                let mut faded = false;
                let mut clicked = false;
                while IsWindow(popup) != 0 && start.elapsed() < Duration::from_secs(10) {
                    assert_ne!(IsIconic(host), 0);
                    assert_eq!(
                        GetForegroundWindow(),
                        foreground,
                        "foreground changed during sample"
                    );
                    let mut alpha = 255;
                    assert_ne!(
                        GetLayeredWindowAttributes(popup, null_mut(), &mut alpha, null_mut()),
                        0
                    );
                    faded |= alpha < 255;
                    if dpi == 144 && start.elapsed() >= Duration::from_millis(1600) {
                        let mut r = RECT::default();
                        assert_ne!(GetClientRect(popup, &mut r), 0);
                        SendMessageW(popup, WM_LBUTTONUP, 0, (r.right - 30) as isize | (30 << 16));
                        clicked = true;
                        break;
                    }
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                assert_eq!(IsWindow(popup), 0);
                assert_eq!(GetForegroundWindow(), foreground);
                assert_ne!(IsIconic(host), 0);
                if dpi == 96 {
                    assert!(faded && start.elapsed() >= Duration::from_millis(5900));
                } else {
                    assert!(clicked && !faded);
                }
                println!(
                    "Dismissed in {:?}. Fade {faded}, close click {clicked}, host remained minimized.",
                    start.elapsed()
                );
            }
            assert_eq!(GetClipboardSequenceNumber(), seq);
            drop(window);
            SetThreadDpiAwarenessContext(prior);
        }
    }

    #[test]
    #[ignore = "displays a six-second preview on the interactive Windows desktop"]
    fn desktop_preview() {
        let _exclusive = DESKTOP.lock().unwrap();
        unsafe {
            let seq = GetClipboardSequenceNumber();
            let foreground = GetForegroundWindow();
            let monitor = MonitorFromWindow(foreground, MONITOR_DEFAULTTOPRIMARY);
            let started = Instant::now();
            let mut state = 0;
            let hr = windows_sys::Win32::UI::Shell::SHQueryUserNotificationState(&mut state);
            assert!(
                preview(),
                "Preview unavailable. Windows notification state {state}, HRESULT {hr}"
            );
            assert!(!preview(), "Only one notice should be visible");
            let popup = FindWindowW(
                windows_sys::w!("Hikyaku.UpdateNotice"),
                windows_sys::w!("Hikyaku update preview"),
            );
            assert!(!popup.is_null() && IsWindowVisible(popup) != 0);
            assert_eq!(GetForegroundWindow(), foreground);
            check_layout(popup, monitor);
            while IsWindow(popup) != 0 && started.elapsed() < Duration::from_secs(9) {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                assert_ne!(GetForegroundWindow(), popup);
                std::thread::sleep(Duration::from_millis(10));
            }
            assert_eq!(IsWindow(popup), 0);
            assert!(started.elapsed() >= Duration::from_millis(5900));
            assert_eq!(
                GetClipboardSequenceNumber(),
                seq,
                "Clipboard sequence changed during test"
            );
            println!(
                "Auto-dismissed in {:?}. No focus or clipboard changes by the notice.",
                started.elapsed()
            );
        }
    }
    #[test]
    fn stable_tags_and_errors() {
        let response = |tag: &str, draft: bool, pre: bool| {
            parse(
                200,
                json!({"tag_name":tag,"draft":draft,"prerelease":pre})
                    .to_string()
                    .as_bytes(),
            )
        };
        assert_eq!(response("v0.10.0", false, false).unwrap(), "0.10.0");
        for tag in [
            "v1.1.0-rc1",
            "1.02.3",
            "1.2",
            "https://example.org",
            "1.2.3\n",
        ] {
            assert!(response(tag, false, false).is_err());
        }
        assert!(response("v1.0.0", true, false).is_err());
        assert!(response("v1.0.0", false, true).is_err());
        assert!(parse(429, b"").is_err());
        assert!(parse(0, b"").is_err());
        assert_eq!(parse(404, b"").unwrap(), "");
    }
    #[test]
    fn reminder_schedule() {
        let t = 100 * DAY;
        let mut p = Preferences {
            latest: "0.10.0".into(),
            checked: t,
            attempted: t,
            ..Default::default()
        };
        assert!(p.should_remind(t));
        assert!(!p.should_remind(t - 1), "future check timestamp");
        p.reminded = t;
        assert!(p.reminder_current(t));
        assert!(!p.should_remind(t + DAY - 1));
        assert!(!p.should_check(t + DAY - 1));
        assert!(p.should_check(t + DAY));
        assert!(p.should_remind(t + DAY));
        assert!(!p.should_remind(t + 7 * DAY));
        p.reminders = false;
        assert!(!p.should_remind(t + DAY));
        p.reminders = true;
        p.automatic = false;
        assert!(!p.should_check(t + DAY));
        p.latest = VERSION.into();
        assert!(!p.should_remind(t + DAY));
    }
    #[test]
    #[ignore = "uses the public GitHub Releases API"]
    fn github_connection() {
        println!("Latest public version {:?}", fetch().unwrap());
    }
}
