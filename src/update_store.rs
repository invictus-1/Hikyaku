//! Serialize the short settings transactions shared by windows in a Windows session.
//! Never hold this guard while fetching metadata or opening the browser.
use super::{Preferences, RegKey, PREF};
use hikyaku::words;
use std::io;
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0},
    System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject},
};

pub(super) trait Store {
    fn read(&self) -> io::Result<String>;
    fn write(&mut self, value: &str) -> io::Result<()>;
}

pub(super) struct Settings<'a> {
    key: &'a RegKey,
    lock: HANDLE,
}

impl<'a> Settings<'a> {
    pub fn acquire(key: Option<&'a RegKey>) -> Result<Self, &'static str> {
        let key = key.ok_or(words::key("Hikyaku update preferences are unavailable."))?;
        // Keep the test mutex separate from any running copy of the app.
        let name = if cfg!(test) {
            windows_sys::w!("Local\\Hikyaku.Test.UpdatePreferences")
        } else {
            windows_sys::w!("Local\\Hikyaku.UpdatePreferences")
        };
        unsafe {
            let lock = CreateMutexW(std::ptr::null(), 0, name);
            if !lock.is_null() {
                if matches!(
                    WaitForSingleObject(lock, 15),
                    WAIT_OBJECT_0 | WAIT_ABANDONED
                ) {
                    return Ok(Self { key, lock });
                }
                CloseHandle(lock);
            }
        }
        Err(words::key(
            "Update settings are busy. Reopen this panel to retry.",
        ))
    }
}
impl Drop for Settings<'_> {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.lock);
            CloseHandle(self.lock);
        }
    }
}
impl Store for Settings<'_> {
    fn read(&self) -> io::Result<String> {
        self.key.get_value(PREF)
    }
    fn write(&mut self, value: &str) -> io::Result<()> {
        self.key.set_value(PREF, &value)
    }
}

impl Preferences {
    pub(super) fn load(store: &impl Store) -> Result<Self, &'static str> {
        let text = match store.read() {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(_) => return Err(words::key("Could not read Hikyaku update settings.")),
        };
        // Only a genuinely absent value gets the first-run defaults. Preserve
        // unreadable records, including ones from an incompatible newer build.
        serde_json::from_str::<Self>(&text)
            .ok()
            .filter(|p| p.latest.is_empty() || super::version(&p.latest).is_some())
            .ok_or(words::key(
                "Unrecognized update settings. The saved record was left intact.",
            ))
    }
}

#[test]
fn competing_windows_take_turns_without_accessing_the_registry() {
    // Only borrow the predefined handle. No read, write or key creation.
    let key = || RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let first = key();
    let guard = Settings::acquire(Some(&first)).unwrap();
    let available = || {
        std::thread::spawn(move || Settings::acquire(Some(&key())).is_ok())
            .join()
            .unwrap()
    };
    assert!(!available());
    drop(guard);
    assert!(available());
}
