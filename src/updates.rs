//! Update metadata only. No downloads or automatic installation.
use super::Msg;
use hikyaku::words::{self, fill, key, tr};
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
    /// Copied at once.
    fn notice_words(title: *const u16, line: *const u16, font: *const u16);
    fn dismiss_reminder();
}
// A null version is a labelled sample. It never consumes a real reminder.
pub fn preview() -> bool {
    say(
        tr("Hikyaku update preview"),
        tr("Sample only   ·   Click to dismiss"),
    );
    unsafe { show_update(std::ptr::null()) }
}
/// What the next reminder says, in its two lines.
fn say(title: &str, line: &str) {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (title, line, font) = (wide(title), wide(line), wide(words::lang().font()));
    unsafe { notice_words(title.as_ptr(), line.as_ptr(), font.as_ptr()) };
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
        403 | 429 => return Err(key("GitHub limited the request. Try again later.")),
        200 => (),
        _ => return Err(key("Could not reach GitHub. Try again later.")),
    }
    let invalid = key("Unable to verify the release version.");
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

#[path = "update_store.rs"]
mod store;
use store::{Settings, Store};
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Preferences {
    automatic: bool,
    reminders: bool,
    checked: u64,
    attempted: u64,
    reminded: u64,
    latest: String,
    #[serde(default)]
    request: u64,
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
            request: 0,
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
    fn current(&self, t: u64) -> bool {
        self.checked > 0 && t.checked_sub(self.checked).is_some_and(|age| age < 7 * DAY)
    }
    fn reminder_current(&self, t: u64) -> bool {
        self.reminders && self.newer() && self.current(t)
    }
    fn should_remind(&self, t: u64) -> bool {
        self.reminder_current(t) && t.saturating_sub(self.reminded) >= DAY
    }
}

pub struct Updates {
    prefs: Preferences,
    pending: Option<u64>,
    error: Option<&'static str>,
    storage_error: Option<&'static str>,
    pub wake: Instant,
}

impl Default for Updates {
    fn default() -> Self {
        Self {
            prefs: Preferences::default(),
            pending: None,
            error: None,
            storage_error: None,
            wake: Instant::now() + Duration::from_secs(3600),
        }
    }
}

enum Action<'a> {
    Command(&'a str, &'a Value),
    Finished(Response),
}

impl Updates {
    pub fn new(proxy: EventLoopProxy<Msg>) -> Self {
        let _ = PROXY.set(Mutex::new(proxy));
        Self::default()
    }
    fn state(&self, t: u64) -> Value {
        let p = &self.prefs;
        json!({"updates":{"version":VERSION,"automatic":p.automatic,"reminders":p.reminders,
            "latest":p.latest,"newer":p.current(t) && p.newer(),"stale":p.checked!=0 && !p.current(t),
            "checked":p.checked,"busy":self.pending.is_some(),"error":self.error.map(tr),
            "storageError":self.storage_error.map(tr)}})
    }
    /// As it is, without asking anybody.
    pub fn shown(&self) -> Value {
        self.state(now())
    }
    fn pause_automatic(&mut self, message: &'static str) {
        self.storage_error = Some(message);
        self.prefs.automatic = false;
        self.prefs.reminders = false;
    }
    // Reload under the shared guard before each decision. An older window
    // must never restore a switch that another window just turned off.
    fn apply<S: Store>(
        &mut self,
        store: Result<S, &'static str>,
        action: Action<'_>,
        t: u64,
        notify: impl FnOnce(&str) -> bool,
    ) -> bool {
        // A failed write (including opting out) must not be silently undone
        // by the next file event or network completion. Retry on panel reopen.
        let store = match (self.storage_error, &action) {
            (_, Action::Command("refreshUpdates", _)) => store,
            (Some(error), _) => Err(error),
            _ => store,
        };
        let mut store = store.and_then(|s| {
            self.prefs = Preferences::load(&s)?;
            self.storage_error = None;
            Ok(s)
        });
        if let Err(e) = &store {
            self.pause_automatic(e);
        }
        let manual = matches!(&action, Action::Command("check", _));
        let mut dirty = false;
        let mut start = false;
        match action {
            Action::Finished(result) => {
                let Some(request) = self.pending.take() else {
                    return false;
                };
                if store.is_ok() && request != self.prefs.request {
                    self.error = None;
                    return false;
                }
                match result {
                    Ok(number) => {
                        self.prefs.latest = number;
                        self.prefs.checked = t;
                        self.error = None;
                        dirty = true;
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            Action::Command(cmd, v) => {
                if cmd == "prefs" && store.is_ok() {
                    if let Some(on) = v["automatic"].as_bool() {
                        self.prefs.automatic = on;
                        dirty = true;
                    }
                    if let Some(on) = v["reminders"].as_bool() {
                        self.prefs.reminders = on;
                        dirty = true;
                    }
                }
                if cmd == "file"
                    && self.pending.is_none()
                    && self.prefs.should_remind(t)
                    && notify(&self.prefs.latest)
                {
                    self.prefs.reminded = t;
                    dirty = true;
                }
                if self.pending.is_none()
                    && (manual || matches!(cmd, "tick" | "prefs") && self.prefs.should_check(t))
                {
                    use std::sync::atomic::{AtomicU32, Ordering};
                    static NEXT: AtomicU32 = AtomicU32::new(1);
                    let request = ((std::process::id() as u64) << 32)
                        | NEXT.fetch_add(1, Ordering::Relaxed) as u64;
                    self.error = None;
                    self.pending = Some(request);
                    self.prefs.request = request;
                    self.prefs.attempted = t;
                    start = true;
                    dirty = true;
                }
            }
        }
        if dirty
            && let Ok(s) = store.as_mut()
            && s.write(&json!(self.prefs).to_string()).is_err()
        {
            self.pause_automatic(
                key("Could not save your change. Reopen this panel to check saved settings."),
            );
            if start && !manual {
                self.pending = None;
                return false;
            }
        }
        start
    }
    pub fn handle(
        &mut self,
        cmd: &str,
        v: &Value,
        key: Option<&RegKey>,
        proxy: EventLoopProxy<Msg>,
    ) -> Value {
        if cmd == "tick" {
            self.wake = Instant::now() + Duration::from_secs(3600);
        }
        let t = now();
        if cmd == "releases" {
            if !unsafe { release_page() } {
                self.error = Some(words::key("Could not open your browser."));
            }
            return self.state(t);
        }
        let start = self.apply(
            Settings::acquire(key),
            Action::Command(cmd, v),
            t,
            |number| {
                say(
                    &fill("Hikyaku {version} is available", &[("version", &number)]),
                    tr("View release notes on GitHub  ↗"),
                );
                let version: Vec<u16> = number.encode_utf16().chain([0]).collect();
                unsafe { show_update(version.as_ptr()) }
            },
        );
        if start
            && std::thread::Builder::new()
                .spawn(move || {
                    let _ = proxy.send_event(Msg::Checked(fetch()));
                })
                .is_err()
        {
            self.pending = None;
            self.error = Some(words::key("Could not start update check."));
        }
        self.arm();
        self.state(t)
    }
    fn arm(&mut self) {
        let t = now();
        if !self.prefs.reminder_current(t) {
            unsafe { dismiss_reminder() };
        }
        let due = self.pending.is_none() && self.prefs.should_remind(t);
        if !unsafe { listen_updates(due, file_selection) } {
            self.error = Some(key("File reminders are unavailable. Check manually in Settings."));
        }
    }
    pub fn finish(&mut self, result: Response, key: Option<&RegKey>) -> Value {
        let t = now();
        let previous = self.prefs.latest.clone();
        self.apply(Settings::acquire(key), Action::Finished(result), t, |_| {
            false
        });
        if self.prefs.latest != previous {
            unsafe { dismiss_reminder() };
        }
        self.arm();
        self.state(t)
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
    #[derive(Default)]
    struct Memory {
        record: Option<String>,
        read_only: bool,
    }
    impl Store for &mut Memory {
        fn read(&self) -> std::io::Result<String> {
            self.record
                .clone()
                .ok_or(std::io::ErrorKind::NotFound.into())
        }
        fn write(&mut self, value: &str) -> std::io::Result<()> {
            if self.read_only {
                return Err(std::io::ErrorKind::PermissionDenied.into());
            }
            self.record = Some(value.to_owned());
            Ok(())
        }
    }
    fn silent(u: &mut Updates, db: &mut Memory, action: Action<'_>, t: u64) -> bool {
        u.apply(Ok(db), action, t, |_| panic!("Unexpected notification"))
    }
    fn cmd(name: &str) -> Action<'_> {
        Action::Command(name, &Value::Null)
    }
    const T: u64 = 100 * DAY;
    #[test]
    fn legacy_settings_survive_manual_checks_and_restart() {
        // First preview format, before cross-window request IDs.
        let original = r#"{"automatic":false,"reminders":false,"checked":0,"attempted":0,"reminded":0,"latest":""}"#;
        let mut db = Memory {
            record: Some(original.into()),
            ..Default::default()
        };
        let mut app = Updates::default();
        assert!(!silent(&mut app, &mut db, cmd("tick"), T));
        assert_eq!(db.record.as_deref(), Some(original));
        assert!(silent(&mut app, &mut db, cmd("check"), T));
        assert!(!silent(&mut app, &mut db, cmd("check"), T));
        let release = parse(
            200,
            br#"{"draft":false,"prerelease":false,"tag_name":"v99.0.0"}"#,
        );
        silent(&mut app, &mut db, Action::Finished(release), T);
        let mut reopened = Updates::default();
        assert!(!silent(&mut reopened, &mut db, cmd("tick"), T + DAY));
        assert!(!reopened.prefs.automatic && !reopened.prefs.reminders);
        assert_eq!(reopened.state(T + DAY)["updates"]["newer"], true);
        assert!(!silent(&mut reopened, &mut db, cmd("file"), T + DAY));
        for t in [T - 1, T + 7 * DAY] {
            let state = reopened.state(t);
            assert_eq!(state["updates"]["stale"], true);
            assert_eq!(state["updates"]["newer"], false);
        }
    }
    #[test]
    fn unknown_records_never_trigger_automatic_checks_or_get_overwritten() {
        for data in [
            "{",
            "{}",
            r#"{"reminders":false}"#,
            r#"{"automatic":false,"reminders":true,"checked":1,"attempted":1,"reminded":0,"latest":"invalid"}"#,
            r#"{"automatic":false,"reminders":true,"checked":1,"attempted":1,"reminded":0,"latest":"","future":1}"#,
        ] {
            let mut db = Memory {
                record: Some(data.into()),
                ..Default::default()
            };
            let mut u = Updates::default();
            assert!(!silent(&mut u, &mut db, cmd("tick"), T));
            assert!(u.storage_error.is_some());
            assert!(silent(&mut u, &mut db, cmd("check"), T));
            silent(&mut u, &mut db, Action::Finished(Ok("99.0.0".into())), T);
            assert_eq!(u.state(T)["updates"]["newer"], true);
            assert!(!silent(&mut u, &mut db, cmd("file"), T));
            assert!(!u.prefs.automatic && !u.prefs.reminders);
            assert_eq!(db.record.as_deref(), Some(data));
        }
    }
    #[test]
    fn two_windows_preserve_both_switches_and_ignore_late_responses() {
        let (mut a, mut b, mut db) = (Updates::default(), Updates::default(), Memory::default());
        assert!(silent(&mut a, &mut db, cmd("tick"), T));
        assert!(!silent(&mut b, &mut db, cmd("tick"), T));
        silent(
            &mut b,
            &mut db,
            Action::Command("prefs", &json!({"reminders":false})),
            T,
        );
        silent(
            &mut a,
            &mut db,
            Action::Command("prefs", &json!({"automatic":false})),
            T,
        );
        assert!(silent(&mut b, &mut db, cmd("check"), T));
        silent(&mut b, &mut db, Action::Finished(parse(404, b"")), T + 1);
        let before = db.record.clone();
        silent(
            &mut a,
            &mut db,
            Action::Finished(Ok("99.0.0".into())),
            T + 2,
        );
        assert_eq!(db.record, before);
        assert_eq!(a.prefs.checked, T + 1);
        assert!(a.prefs.latest.is_empty());
        assert!(!a.prefs.automatic && !a.prefs.reminders);
        assert!(!silent(&mut a, &mut db, cmd("file"), T + 3));
    }
    #[test]
    fn busy_desktop_cooldown_offline_and_withdrawn_release() {
        let (mut a, mut b, mut db) = (Updates::default(), Updates::default(), Memory::default());
        assert!(silent(&mut a, &mut db, cmd("tick"), T));
        silent(&mut a, &mut db, Action::Finished(Ok("99.0.0".into())), T);
        let mut attempts = 0;
        for shown in [false, true] {
            assert!(!a.apply(Ok(&mut db), cmd("file"), T, |v| {
                attempts += 1;
                assert_eq!(v, "99.0.0");
                shown
            }));
            assert_eq!(a.prefs.reminded, if shown { T } else { 0 });
        }
        assert_eq!(attempts, 2);
        assert!(!silent(&mut b, &mut db, cmd("file"), T + DAY - 1));
        assert!(silent(&mut b, &mut db, cmd("tick"), T + DAY));
        assert!(!silent(&mut b, &mut db, cmd("file"), T + DAY));
        silent(&mut b, &mut db, Action::Finished(parse(0, b"")), T + DAY);
        assert!(b.error.is_some());
        assert_eq!(b.prefs.checked, T);
        assert!(b.prefs.should_remind(T + DAY));
        assert!(silent(&mut b, &mut db, cmd("check"), T + DAY));
        silent(&mut b, &mut db, Action::Finished(parse(404, b"")), T + DAY);
        assert!(!silent(&mut a, &mut db, cmd("file"), T + DAY));
        assert!(a.prefs.latest.is_empty());
    }
    #[test]
    fn write_failure_stays_paused_and_manual_check_still_works() {
        let mut db = Memory {
            read_only: true,
            ..Default::default()
        };
        let mut u = Updates::default();
        assert!(!silent(&mut u, &mut db, cmd("tick"), T));
        assert!(u.storage_error.is_some());
        assert!(silent(&mut u, &mut db, cmd("check"), T));
        silent(&mut u, &mut db, Action::Finished(Ok("99.0.0".into())), T);
        assert_eq!(u.prefs.latest, "99.0.0");
        assert!(!silent(&mut u, &mut db, cmd("file"), T));
        assert!(!silent(&mut u, &mut db, cmd("tick"), T + DAY));
        assert!(db.record.is_none());
        db.read_only = false;
        assert!(!silent(&mut u, &mut db, cmd("refreshUpdates"), T + DAY));
        assert!(u.storage_error.is_none());
    }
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
                        wake: Instant::now(),
                        ..Default::default()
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
                ..Default::default()
            };
            let wake = updates.wake;
            let mut db = Memory {
                record: Some(json!(updates.prefs).to_string()),
                ..Default::default()
            };
            assert!(!silent(&mut updates, &mut db, cmd("file"), now()));
            updates.arm();
            assert_eq!(updates.wake, wake);
            assert_eq!(updates.prefs.reminded, 0);
            assert!(updates.pending.is_none() && updates.error.is_none());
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
            latest: "99.0.0".into(),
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
