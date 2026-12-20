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
    fn should_remind(&self, t: u64) -> bool {
        self.reminders
            && self.newer()
            && self.checked > 0
            && t.saturating_sub(self.checked) < 7 * DAY
            && t.saturating_sub(self.reminded) >= DAY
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
        self.wake = Instant::now() + Duration::from_secs(3600);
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
        if !unsafe { listen_updates(self.prefs.should_remind(now()), file_selection) } {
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
        p.reminded = t;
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
