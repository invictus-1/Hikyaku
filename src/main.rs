#![cfg_attr(not(feature = "console"), windows_subsystem = "windows")]
mod explorer;
mod setup;
mod shell;
mod updates;
#[cfg(test)]
mod window_tests;
use hikyaku::{
    hash::NAMES,
    transfer::*,
    words::{self, sentences, tr},
};
use serde_json::{Value, json};
use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread,
};
use tao::platform::windows::IconExtWindows;
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    platform::windows::{WindowBuilderExtWindows, WindowExtWindows},
    window::{ProgressBarState, ProgressState, UserAttentionType, Window, WindowBuilder},
};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};
use wry::{DragDropEvent, WebViewBuilder, WebViewBuilderExtWindows};

enum Msg {
    Checked(Result<String, &'static str>),
    FileSelection,
    Review(Value, std::sync::mpsc::Sender<Conflict>),
    Cmd(Value),
    Js(Value),
    Finish(Option<String>),
    Paste(shell::Paste),
}
/// Rows sent to the page at once.
const PAGE: usize = 200;
/// So long without any answer, and the page says that the drive keeps it waiting.
const SILENT: std::time::Duration = std::time::Duration::from_secs(4);
/// Files listed in the question about existing ones. The rest is only counted.
const LISTED: usize = 500;

fn show(web: &wry::WebView, v: Value) {
    let _ = web.evaluate_script(&format!("window.receive({v})"));
}
fn warn(web: &wry::WebView, s: &str) {
    show(web, json!({ "warn": s }));
}
/// Files for the page. Names that aren't valid text can't be shown or written to
/// a record, so they are left out, and said so.
fn chosen(paths: &[PathBuf]) -> Value {
    let good = paths.iter().filter_map(|p| p.to_str()).collect::<Vec<_>>();
    let mut v = json!({ "add": good });
    if good.len() < paths.len() {
        v["warn"] = tr("A name with characters Windows can't show was left out. Rename it first, or choose the folder it is in.").into();
    }
    v
}
fn window_builder() -> WindowBuilder {
    WindowBuilder::new()
        .with_title("Hikyaku · 飛脚")
        .with_window_icon(tao::window::Icon::from_resource(1, None).ok())
        .with_inner_size(LogicalSize::new(774, 584))
        .with_min_inner_size(LogicalSize::new(650, 530))
        .with_decorations(false)
        .with_undecorated_shadow(true)
}
/// Alt or F10 alone would open a menu nobody sees: the page waits for it, and
/// the next key is lost. Alt+Space comes with its space and still opens the one
/// to move the window with.
fn opens_no_menu(window: &Window) {
    use windows_sys::Win32::{
        Foundation::HWND,
        UI::{
            Shell::{DefSubclassProc, SetWindowSubclass},
            WindowsAndMessaging::{SC_KEYMENU, WM_SYSCOMMAND},
        },
    };
    unsafe extern "system" fn heard(
        window: HWND,
        message: u32,
        w: usize,
        l: isize,
        _: usize,
        _: usize,
    ) -> isize {
        if message == WM_SYSCOMMAND && w as u32 & 0xFFF0 == SC_KEYMENU && l == 0 {
            return 0;
        }
        unsafe { DefSubclassProc(window, message, w, l) }
    }
    // SAFETY: our own window, on the thread that made it.
    unsafe { SetWindowSubclass(window.hwnd() as HWND, Some(heard), 1, 0) };
}
fn window_html() -> String {
    include_str!("../ui/index.html")
        .replace(
            "@CSS@",
            concat!(
                include_str!("../ui/themes.css"),
                include_str!("../ui/app.css")
            ),
        )
        .replace("@SCENE@", include_str!("../assets/scene.svg"))
        .replace(
            "@SCRIPT@",
            concat!(include_str!("../ui/words.js"), include_str!("../ui/app.js")),
        )
        .replace("@WORDS@", &words::json())
}
/// The language chosen in Settings. Empty means the same as Windows, and so does anything unknown.
fn chosen_language() -> String {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey("Software\\Hikyaku")
        .and_then(|k| k.get_value("Language"))
        .unwrap_or_default()
}
/// What was pasted in Explorer, or chosen there in the right-click menu, as the page wants it.
fn requested(file: Option<std::ffi::OsString>) -> Result<Value, &'static str> {
    let home = std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Hikyaku"));
    let found = home.zip(file).and_then(|(home, f)| explorer::take(&home, &PathBuf::from(f)));
    let mut r = found.ok_or(tr(
        "What Explorer sent couldn’t be read. Nothing was copied or moved.",
    ))?;
    if r.what == "paste" {
        let p = shell::clipboard().filter(|p| p.cut || p.copy);
        let p = p.ok_or(tr("Copy files in Explorer first."))?;
        r.what = if p.cut { "move" } else { "copy" }.into();
        r.files = p.files;
    }
    let (files, target) = (r.files.iter().map(|f| f.to_str()).collect::<Option<Vec<_>>>(), r.target.to_str());
    let (Some(files), Some(target)) = (files, target) else {
        return Err(tr(
            "This name has characters Windows can't show. Rename it first.",
        ));
    };
    let shown = json!({"what": r.what, "files": files, "dest": target});
    if r.what == "move" {
        shell::forget_cut(&r.files);
    }
    Ok(shown)
}
fn main() {
    // Portable package smoke test. Never start WebView, IPC, update checks or Explorer.
    if std::env::args_os()
        .skip(1)
        .eq([std::ffi::OsString::from("--self-check")])
    {
        for (name, expected) in [
            (
                "BLAKE3",
                "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85",
            ),
            (
                "SHA-256",
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            ),
        ] {
            let mut hash = hikyaku::hash::hasher(name, false);
            hash.update(b"abc");
            if hash.finish() != expected {
                std::process::exit(1);
            }
        }
        return;
    }
    let words = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    // The setup speaks the language of Windows.
    words::speak("");
    if let Some(mode) = std::env::current_exe()
        .ok()
        .and_then(|exe| setup::mode(&words, &exe))
    {
        std::process::exit(setup::run(mode, words.iter().any(|a| a == "--silent")));
    }
    words::speak(&chosen_language());
    if !setup::can_draw() {
        return setup::tell(tr(setup::CANT_DRAW));
    }
    // Explorer's own request. One that can't be read is never guessed.
    let request = match words.iter().position(|a| a == "--request") {
        None => None,
        Some(i) => match requested(std::env::args_os().nth(i + 2)) {
            Ok(r) => Some(r),
            Err(why) => return setup::tell(why),
        },
    };
    let event_loop = EventLoopBuilder::<Msg>::with_user_event().build();
    let window = window_builder()
        .with_visible(true)
        .build(&event_loop)
        .unwrap();
    opens_no_menu(&window);
    let proxy = event_loop.create_proxy();
    let ipc = proxy.clone();
    let dd = proxy.clone();
    let local = std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Hikyaku"));
    let mut context = wry::WebContext::new(local.as_ref().map(|p| p.join("WebView2")));
    let web = WebViewBuilder::new_with_web_context(&mut context)
        .with_html(window_html())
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
        .with_drag_drop_handler(move |ev| {
            let over = matches!(ev, DragDropEvent::Enter { .. });
            if let DragDropEvent::Drop { paths, .. } = &ev {
                let _ = dd.send_event(Msg::Js(chosen(paths)));
            }
            if !matches!(ev, DragDropEvent::Over { .. }) {
                let _ = dd.send_event(Msg::Js(json!({ "over": over })));
            }
            true
        })
        .with_ipc_handler(move |req| {
            if let Ok(v) = serde_json::from_str(req.body()) {
                let _ = ipc.send_event(Msg::Cmd(v));
            }
        })
        .build(&window)
        .expect("WebView2 is required");
    let settings = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey("Software\\Hikyaku")
        .ok()
        .map(|r| r.0);
    let args = std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.exists())
        .collect();
    let mut app = App {
        updates: updates::Updates::new(proxy.clone()),
        window,
        web,
        proxy,
        settings,
        jobs: local.map(|p| p.join("Jobs")),
        args,
        request,
        explorer: setup::installed_here().map(explorer::Place::new),
        enabled: Arc::new(AtomicBool::new(false)),
        busy: Arc::new(AtomicBool::new(false)),
        listening: false,
        automatic: false,
        review: None,
        pending: None,
        accepted: None,
        running: false,
        waiting: false,
        ctl: Arc::new(Control::default()),
        last: None,
        exit: false,
    };
    event_loop.run(move |event, _, flow| {
        // Wry keeps its profile open for as long as the window lives.
        let _ = &context;
        if std::time::Instant::now() >= app.updates.wake {
            app.update("tick", &Value::Null);
        }
        *flow = ControlFlow::WaitUntil(app.updates.wake);
        match event {
            Event::UserEvent(msg) => app.message(msg),
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => app.close(),
            _ => (),
        }
        if app.exit {
            *flow = ControlFlow::Exit;
        }
    });
}

struct App {
    updates: updates::Updates,
    window: Window,
    web: wry::WebView,
    proxy: EventLoopProxy<Msg>,
    settings: Option<RegKey>,
    jobs: Option<PathBuf>,
    args: Vec<PathBuf>,
    /// From Explorer, for the page to begin with.
    request: Option<Value>,
    /// Only the installed Hikyaku can be asked by Explorer.
    explorer: Option<explorer::Place>,
    /// Ctrl+V in Explorer comes to Hikyaku.
    enabled: Arc<AtomicBool>,
    busy: Arc<AtomicBool>,
    listening: bool,
    automatic: bool,
    /// The question about existing files is open.
    review: Option<std::sync::mpsc::Sender<Conflict>>,
    pending: Option<shell::Paste>,
    accepted: Option<shell::Paste>,
    running: bool,
    /// Copies wait in the queue.
    waiting: bool,
    ctl: Arc<Control>,
    /// The last transfer, to find its record when the failed files are tried again.
    last: Option<Job>,
    exit: bool,
}
impl App {
    fn show(&self, v: Value) {
        show(&self.web, v);
    }
    /// What pasting in Explorer does. Null: this Hikyaku isn't installed.
    fn in_explorer(&self) -> Value {
        self.explorer.as_ref().map_or(Value::Null, |place| {
            let now = place.now();
            json!({"way": now.way, "menu": now.menu})
        })
    }
    fn warn(&self, s: &str) {
        warn(&self.web, s);
    }
    fn update(&mut self, cmd: &str, v: &Value) {
        let state = self
            .updates
            .handle(cmd, v, self.settings.as_ref(), self.proxy.clone());
        self.show(state);
    }
    fn close(&mut self) {
        if self.running {
            self.warn(tr("Stop the transfer before closing."));
        } else if self.waiting {
            self.show(json!({"confirmExit":true}));
        } else {
            self.exit = true;
        }
    }
    fn front(&self) {
        self.window.set_minimized(false);
        self.window.set_visible(true);
        self.window.set_focus();
    }
    /// Progress on the taskbar button.
    fn taskbar(&self, state: ProgressState, progress: u64) {
        self.window.set_progress_bar(ProgressBarState {
            state: Some(state),
            progress: Some(progress),
            desktop_filename: None,
        });
    }
    /// Runs a file dialog beside the window. Its result goes to the page.
    /// Opens in front of this window, which waits for it.
    fn dialog(&self) -> rfd::FileDialog {
        rfd::FileDialog::new().set_parent(&self.window)
    }
    fn beside(&self, work: impl FnOnce() -> Option<Value> + Send + 'static) {
        let proxy = self.proxy.clone();
        thread::spawn(move || {
            if let Some(v) = work() {
                let _ = proxy.send_event(Msg::Js(v));
            }
        });
    }
    fn message(&mut self, msg: Msg) {
        match msg {
            Msg::Checked(result) => {
                let state = self.updates.finish(result, self.settings.as_ref());
                self.show(state);
            }
            Msg::FileSelection => self.update("file", &Value::Null),
            Msg::Js(v) => self.show(v),
            Msg::Review(data, answer) => {
                if !self.ctl.is_stopped() {
                    self.review = Some(answer);
                    self.front();
                    self.show(data);
                }
            }
            Msg::Paste(p) => {
                if self.running || self.pending.is_some() {
                    return self.warn(tr("Another transfer is active. Paste again when ready."));
                }
                self.front();
                self.show(json!({"paste":p.files,"dest":p.target,"cut":p.cut,"auto":self.automatic && (p.copy||p.cut)}));
                self.pending = Some(p);
            }
            Msg::Finish(error) => self.finished(error),
            Msg::Cmd(v) => self.command(&v),
        }
    }
    fn finished(&mut self, error: Option<String>) {
        self.review = None;
        self.running = false;
        self.busy.store(false, Relaxed);
        let c = &self.ctl;
        let kept = c.farewell.lock().unwrap().as_ref().map_or(0, |f| f.kept);
        let clean = error.is_none()
            && c.failed.load(Relaxed) == 0
            && c.skipped.load(Relaxed) == 0
            && !c.is_stopped();
        self.taskbar(ProgressState::None, 0);
        if !self.window.is_focused() {
            self.window
                .request_user_attention(Some(UserAttentionType::Informational));
        }
        self.show(json!({
            "done": true, "error": error, "clean": clean && kept == 0,
            "exportable": clean && c.can_export(),
        }));
    }
    fn command(&mut self, v: &Value) {
        let on = v["on"] == true;
        match v["cmd"].as_str().unwrap_or("") {
            "previewReminder" => {
                if !updates::preview() {
                    self.warn(tr("Windows is busy or a reminder is already visible. Try again later."));
                }
            }
            cmd @ ("check" | "prefs" | "releases" | "refreshUpdates") => self.update(cmd, v),
            "ready" => {
                eprintln!("Hikyaku ready");
                let saved = |name: &str| {
                    self.settings
                        .as_ref()
                        .and_then(|k| k.get_value::<String, _>(name).ok())
                        .unwrap_or_default()
                };
                let choices = serde_json::from_str::<Value>(&saved("Choices")).unwrap_or_default();
                let mut first = chosen(&self.args);
                first["init"] = json!(NAMES);
                first["theme"] = saved("Theme").into();
                first["choices"] = choices;
                first["language"] = saved("Language").into();
                first["settings"] = std::env::args_os().any(|a| a == "--settings").into();
                if let Some(place) = &self.explorer {
                    // Also after an update of Hikyaku by hand, or a tick in the question.
                    let _ = place.refresh();
                }
                first["explorer"] = self.in_explorer();
                first["request"] = self.request.take().into();
                self.show(first);
                self.update("tick", &Value::Null);
                self.window.set_visible(true);
            }
            "theme" => self.save("Theme", v["theme"].as_str()),
            "language" => {
                let chosen = v["language"].as_str().unwrap_or("");
                self.save("Language", Some(chosen));
                words::speak(chosen);
                if let Some(place) = &self.explorer {
                    let _ = place.refresh();
                }
                let words = serde_json::from_str::<Value>(&words::json()).unwrap_or_default();
                self.show(json!({ "words": words }));
                self.show(self.updates.shown());
            }
            "explorer in" => {
                if let Some(place) = &self.explorer {
                    let way = v["way"].as_str().unwrap_or("");
                    let wanted = explorer::Choice::new(way, v["menu"] == true);
                    if let Err(e) = place.set(&wanted) {
                        self.warn(&sentences(&[
                            tr("Hikyaku couldn’t be added to Explorer. Windows does everything as before."),
                            &e.to_string(),
                        ]));
                    }
                }
                self.show(json!({ "explorer": self.in_explorer() }));
            }
            "choices" => self.save("Choices", Some(&v["choices"].to_string())),
            "drag" => {
                let _ = self.window.drag_window();
            }
            "min" => self.window.set_minimized(true),
            "max" => self.window.set_maximized(!self.window.is_maximized()),
            "close" => self.close(),
            "waiting" => self.waiting = v["count"].as_u64().is_some_and(|n| n > 0),
            "exitQueue" if !self.running => self.exit = true,
            "shell" => {
                self.automatic = on && v["auto"] == true;
                self.enabled.store(on, Relaxed);
                if !self.listening {
                    self.listening = true;
                    let proxy = self.proxy.clone();
                    shell::listen(self.enabled.clone(), self.busy.clone(), move |p| {
                        let _ = proxy.send_event(match p {
                            Ok(p) => Msg::Paste(p),
                            Err(e) => Msg::Js(json!({ "warn": e })),
                        });
                    });
                }
            }
            cmd @ ("dismiss" | "explorer") if !self.running => {
                if let Some(p) = self.pending.take()
                    && cmd == "explorer"
                    && !shell::fallback(&p)
                {
                    self.warn(tr("Clipboard or folder changed. Paste again in Explorer."));
                }
                self.busy.store(false, Relaxed);
            }
            "accept" if !self.running => {
                self.accepted = self.pending.take().filter(shell::current);
                self.busy.store(false, Relaxed);
                self.show(json!({"accepted":self.accepted.is_some(),"policy":v["policy"]}));
            }
            "licences" => {
                self.show(json!({"licences":include_str!("../licenses/THIRD-PARTY.txt")}))
            }
            "clipboard" => match shell::clipboard() {
                Some(p) => self.show(chosen(&p.files)),
                None => self.warn(tr("Copy files in Explorer first.")),
            },
            "pick" => {
                let kind = v["kind"].as_str().unwrap_or("").to_owned();
                let dialog = self.dialog();
                self.beside(move || {
                    let one = |key: &str, p: PathBuf| match p.to_str() {
                        Some(p) => json!({ key: p }),
                        None => json!({"warn":tr("This name has characters Windows can't show. Rename it first.")}),
                    };
                    match kind.as_str() {
                        "manifest" => dialog.pick_file().map(|p| one("manifest", p)),
                        "destination" => dialog.pick_folder().map(|p| one("dest", p)),
                        "folder" => dialog.pick_folders().map(|p| chosen(&p)),
                        _ => dialog.pick_files().map(|p| chosen(&p)),
                    }
                });
            }
            "jobs" if !self.running => {
                let dir = self.jobs.clone();
                let before = v["before"].as_str().map(str::to_owned);
                let request = v["request"].as_u64();
                self.beside(move || {
                    let page = folder(dir.as_deref()).and_then(|d| history_page(d, before.as_deref()));
                    Some(match page {
                        Ok(page) => json!({"jobs":page.jobs,"older":page.older,"request":request}),
                        Err(e) => json!({"historyError":sentences(&[tr("Cannot read transfer history."), &e.to_string()]),"request":request}),
                    })
                });
            }
            "forget" if !self.running => {
                let dir = self.jobs.clone();
                let id = v["id"].as_str().unwrap_or("").to_owned();
                let anyway = v["anyway"] == true;
                self.beside(move || {
                    Some(match folder(dir.as_deref()).and_then(|d| forget(d, &id, anyway)) {
                        Ok(Some(left)) if !anyway => json!({ "leftover": id, "why": left.why() }),
                        Ok(_) => json!({ "forgot": id }),
                        Err(e) => json!({"warn":sentences(&[tr("The entry stays in the list."), &e.to_string()])}),
                    })
                });
            }
            "retry" if !self.running => {
                let dir = self.jobs.clone();
                let last = serde_json::to_value(&self.last).unwrap_or_default();
                self.beside(move || {
                    let open = folder(dir.as_deref()).and_then(hikyaku::transfer::pending);
                    // Resume can't change a policy, so sources and destination are enough.
                    let found = open.unwrap_or_default().into_iter().find(|p| {
                        serde_json::to_value(p).is_ok_and(|p| {
                            p["job"]["sources"] == last["sources"]
                                && p["job"]["destination"] == last["destination"]
                        })
                    });
                    Some(json!({ "retry": found }))
                });
            }
            "start" | "recheck" => self.start(v),
            "pause" => self.ctl.set_paused(on),
            "resolve" => {
                if let Some(answer) = self.review.take() {
                    let _ = answer.send(match v["choice"].as_str() {
                        Some("skip") => Conflict::Skip,
                        Some("both") => Conflict::Both,
                        Some("replace") => Conflict::Replace,
                        _ => Conflict::Ask,
                    });
                }
            }
            "cancel" => {
                self.ctl.stop();
                self.review = None;
            }
            "stats" => self.stats(v),
            "rows" => self.rows(v),
            "manifestSave" if !self.running && self.ctl.can_export() => {
                let c = self.ctl.clone();
                let ext = match v["algorithm"].as_str() {
                    Some("SHA-256") => "sha256",
                    Some("SHA-512") => "sha512",
                    Some("BLAKE3") => "b3",
                    Some("MD5") => "md5",
                    _ => "txt",
                };
                let dialog = self.dialog();
                self.beside(move || {
                    save_as(
                        dialog,
                        &format!("checksums.{ext}"),
                        tr("Checksum list saved"),
                        |p| export_manifest(&c, p),
                    )
                });
            }
            "save" if !self.running => {
                let c = self.ctl.clone();
                let algorithm = v["algorithm"].clone();
                let dialog = self.dialog();
                self.beside(move || {
                    save_as(dialog, "Hikyaku-report.json", tr("Report saved"), |p| {
                        let log = c.log.lock().unwrap();
                        let farewell = c.farewell.lock().unwrap();
                        let mut f = File::create_new(p)?;
                        let report = json!({"algorithm":algorithm,"originals":*farewell});
                        let mut out = io::BufWriter::new(&f);
                        write_report(&mut out, &report, &log)?;
                        io::Write::flush(&mut out)?;
                        drop(out);
                        io::Write::flush(&mut f)?;
                        f.sync_all()
                    })
                });
            }
            _ => (),
        }
    }
    fn save(&self, name: &str, value: Option<&str>) {
        if let (Some(key), Some(value)) = (&self.settings, value)
            && value.len() < 1000
        {
            let _ = key.set_value(name, &value);
        }
    }
    fn stats(&self, v: &Value) {
        let c = &self.ctl;
        let phase = c.current.lock().unwrap().clone();
        let load = |n: &std::sync::atomic::AtomicU64| n.load(Relaxed);
        let (total, bytes, checked) = (load(&c.total), load(&c.bytes), load(&c.checked));
        let (work, whole) = c.progress(v["verify"] == true);
        if self.running {
            let done = (work * 100).checked_div(whole).unwrap_or(0);
            self.taskbar(
                match (v["paused"] == true, c.failed.load(Relaxed) > 0) {
                    (true, _) => ProgressState::Paused,
                    (_, true) => ProgressState::Error,
                    _ => ProgressState::Normal,
                },
                done.clamp(1, 100),
            );
        }
        let log = c.log.lock().unwrap();
        // Only looked for once, at the end.
        let problem = (!self.running && c.failed.load(Relaxed) > 0)
            .then(|| log.iter().find(|e| e.status == "Failed"))
            .flatten()
            .map(|e| format!("{}: {}", name(&e.source), e.detail));
        let data = json!({"generation":v["generation"],"stats":{
            "phase":phase,"total":total,"count":c.count.load(Relaxed),"bytes":bytes,
            "reused":load(&c.reused),"checked":checked,"workers":c.workers.load(Relaxed),
            "success":c.complete.load(Relaxed),"failed":c.failed.load(Relaxed),
            "skipped":c.skipped.load(Relaxed),"size":log.len(),"problem":problem,
            "farewell":*c.farewell.lock().unwrap(),"work":[work, whole],
            "silent":c.gauge.silence() >= SILENT,"eased":c.gauge.eased().is_some(),
        }});
        drop(log);
        self.show(data);
    }
    /// A part of the file report: everything, or one kind of result.
    fn rows(&self, v: &Value) {
        let from = v["offset"].as_u64().unwrap_or(0) as usize;
        let kind = v["kind"].as_str().unwrap_or("all");
        let log = self.ctl.log.lock().unwrap();
        let fits = |e: &&Entry| match kind {
            "failed" => e.status == "Failed",
            "skipped" => e.status == "Skipped",
            "noted" => !e.detail.is_empty() && e.status != "Failed" && e.status != "Skipped",
            _ => true,
        };
        let rows = log
            .iter()
            .filter(fits)
            .skip(from)
            .take(PAGE + 1)
            .collect::<Vec<_>>();
        let more = rows.len() > PAGE;
        let rows = serde_json::to_value(&rows[..rows.len().min(PAGE)]).unwrap_or_default();
        self.show(
            json!({"rows":rows,"offset":from,"kind":kind,"more":more,"request":v["request"]}),
        );
    }
    fn start(&mut self, v: &Value) {
        if self.running {
            return self.warn(tr("Another transfer is active."));
        }
        let audit = v["cmd"] == "recheck";
        let Ok(job) = serde_json::from_value::<Job>(v["job"].clone()) else {
            return self.show(json!({"done":true,"error":tr("Invalid transfer settings")}));
        };
        self.pending = None;
        self.last = Some(job.clone());
        self.busy.store(true, Relaxed);
        self.running = true;
        self.ctl = Arc::new(Control::default());
        let text = |key: &str| v[key].as_str().map(str::to_owned);
        let explorer = v["fromExplorer"] == true;
        let work = Work {
            job,
            audit,
            explorer,
            resume: text("resume"),
            revision: text("revision"),
            manifest: text("manifest").map(PathBuf::from),
            selection: self.accepted.take().filter(|_| explorer),
            dir: self.jobs.clone(),
        };
        let (c, proxy) = (self.ctl.clone(), self.proxy.clone());
        thread::spawn(move || {
            let result = std::panic::catch_unwind(|| work.run(&c, &proxy))
                .map_err(|_| tr("Something unexpected stopped the transfer. Finished files are complete. Open Recovery to go on.").to_owned())
                .and_then(|v| v.map_err(|e| e.to_string()));
            let _ = proxy.send_event(Msg::Finish(result.err()));
        });
    }
}
fn name(p: &Path) -> String {
    p.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}
fn folder(dir: Option<&Path>) -> io::Result<&Path> {
    dir.ok_or_else(|| io::Error::other(tr("Local app data folder unavailable")))
}
fn save_as(
    dialog: rfd::FileDialog,
    name: &str,
    done: &str,
    write: impl FnOnce(&Path) -> io::Result<()>,
) -> Option<Value> {
    let path = dialog.set_file_name(name).save_file()?;
    Some(json!({"warn":match write(&path) {
        Ok(()) => done.to_owned(),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists =>
            tr("That file exists already. Choose another name.").into(),
        Err(e) => e.to_string(),
    }}))
}
/// One line for each file, so that a long report opens in any editor.
fn write_report(out: &mut impl io::Write, head: &Value, log: &[Entry]) -> io::Result<()> {
    let head = head.to_string();
    write!(out, "{},\"files\":[", head.trim_end_matches('}'))?;
    for (i, e) in log.iter().enumerate() {
        out.write_all(if i == 0 { b"\n" } else { b",\n" })?;
        serde_json::to_writer(&mut *out, e)?;
    }
    out.write_all(b"\n]}\n")
}

/// Everything a transfer needs, away from the window.
struct Work {
    job: Job,
    audit: bool,
    explorer: bool,
    resume: Option<String>,
    revision: Option<String>,
    manifest: Option<PathBuf>,
    selection: Option<shell::Paste>,
    dir: Option<PathBuf>,
}
impl Work {
    fn run(&self, c: &Control, proxy: &EventLoopProxy<Msg>) -> io::Result<std::time::Duration> {
        let dir = folder(self.dir.as_deref())?;
        let saved = self.audit || self.resume.is_some();
        let same = |p: &shell::Paste| shell::matches_job(p, &self.job) && shell::current(p);
        if self.explorer && (saved || !self.selection.as_ref().is_some_and(same)) {
            return Err(io::Error::other(tr(
                "Clipboard or Explorer folder changed. Paste again.",
            )));
        }
        if let Some(path) = &self.manifest {
            if self.explorer || saved {
                return Err(io::Error::other(tr(
                    "Choose Test to check a checksum list",
                )));
            }
            return verify_manifest(&self.job, c, path);
        }
        if saved {
            let (Some(id), Some(revision)) = (&self.resume, &self.revision) else {
                return Err(io::Error::other(tr(
                    "Open Recovery and choose the transfer again.",
                )));
            };
            let action = if self.audit {
                RecoveryAction::Recheck
            } else {
                RecoveryAction::Resume
            };
            return reviewed_action(dir, id, revision, action, c);
        }
        run_interactive(&self.job, c, dir, &|rows| {
            let (tx, rx) = std::sync::mpsc::channel();
            let moving = matches!(self.job.mode, Mode::Move);
            let same = rows.iter().any(|r| r.source == r.target);
            let listed = serde_json::to_value(&rows[..rows.len().min(LISTED)])?;
            proxy
                .send_event(Msg::Review(
                    json!({"collisions":listed,"count":rows.len(),"same":same,"moving":moving}),
                    tx,
                ))
                .map_err(|_| io::Error::other(tr("Window closed")))?;
            let decision = rx.recv().map_err(|_| io::Error::other("Stopped"))?;
            if !matches!(decision, Conflict::Ask)
                && self.selection.as_ref().is_some_and(|p| !shell::current(p))
            {
                return Err(io::Error::other(tr(
                    "Clipboard or Explorer folder changed during review. Paste again.",
                )));
            }
            Ok(decision)
        })
    }
}
