#![cfg_attr(not(feature = "console"), windows_subsystem = "windows")]
mod shell;
mod updates;
#[cfg(test)]
mod window_tests;
use hikyaku::{hash::NAMES, transfer::*};
use serde_json::{Value, json};
use std::{
    fs::File,
    path::PathBuf,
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
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::windows::WindowBuilderExtWindows,
    window::WindowBuilder,
};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};
use wry::{DragDropEvent, WebViewBuilder};

enum Msg {
    Checked(Result<String, &'static str>),
    FileSelection,
    Review(Value, std::sync::mpsc::Sender<Conflict>),
    Cmd(Value),
    Js(Value),
    Finish(Option<String>),
    Paste(shell::Paste),
}
fn show(web: &wry::WebView, v: Value) {
    let _ = web.evaluate_script(&format!("window.receive({v})"));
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
fn window_html() -> String {
    include_str!("../ui/index.html")
        .replace("@CSS@", include_str!("../ui/app.css"))
        .replace("@SCENE@", include_str!("../assets/scene.svg"))
        .replace("@SCRIPT@", include_str!("../ui/app.js"))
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
    let event_loop = EventLoopBuilder::<Msg>::with_user_event().build();
    let window = window_builder()
        .with_visible(true)
        .build(&event_loop)
        .unwrap();
    let proxy = event_loop.create_proxy();
    let ipc = proxy.clone();
    let dd = proxy.clone();
    let html = window_html();
    let profile =
        std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Hikyaku/WebView2"));
    let mut context = wry::WebContext::new(profile);
    let web = WebViewBuilder::new_with_web_context(&mut context)
        .with_html(html)
        .with_background_color((16, 20, 28, 255))
        .with_navigation_handler({
            let initial = std::cell::Cell::new(true);
            move |url| {
                (url.starts_with("data:text/html;charset=utf-8;base64,") || url == "about:blank")
                    && initial.replace(false)
            }
        })
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_drag_drop_handler(move |ev| {
            if let DragDropEvent::Drop { paths, .. } = ev {
                let _ = dd.send_event(Msg::Js(json!({"add":paths})));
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
    let enabled = Arc::new(AtomicBool::new(false));
    let busy = Arc::new(AtomicBool::new(false));
    let mut listening = false;
    let mut automatic = false;
    let mut review = None;
    let mut pending = None;
    let mut accepted_paste = None;
    let mut running = false;
    let mut waiting = false;
    let mut ctl = Arc::new(Control::default());
    let jobs = std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Hikyaku/Jobs"));
    let settings = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey("Software\\Hikyaku")
        .ok()
        .map(|r| r.0);
    let mut updates = updates::Updates::new(proxy.clone());
    let args = std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .collect::<Vec<_>>();
    let warn = |web: &wry::WebView, s: &str| show(web, json!({"warn":s}));
    event_loop.run(move |event,_,flow|{
 let proxy=proxy.clone();
 if std::time::Instant::now() >= updates.wake {
    show(&web,updates.handle("tick",&Value::Null,settings.as_ref(),proxy.clone()));
 }
 *flow=ControlFlow::WaitUntil(updates.wake);
 match event{
 Event::UserEvent(Msg::Checked(result))=>show(&web,updates.finish(result,settings.as_ref())),
 Event::UserEvent(Msg::FileSelection)=>show(&web,updates.handle("file",&Value::Null,settings.as_ref(),proxy)),
 Event::WindowEvent{event:WindowEvent::CloseRequested,..}=>if running{warn(&web,"Stop the transfer before closing.")}else if waiting{show(&web,json!({"confirmExit":true}))}else{*flow=ControlFlow::Exit},
 Event::UserEvent(Msg::Js(v))=>show(&web,v),
 Event::UserEvent(Msg::Review(data,response))=>{
 if ctl.is_stopped(){return}
 review=Some(response);window.set_minimized(false);window.set_focus();show(&web,data);
 }
 Event::UserEvent(Msg::Paste(p))=>{
 if running||pending.is_some(){warn(&web,"Another transfer is active. Paste again when ready.");return}
 window.set_minimized(false);window.set_visible(true);window.set_focus();
 show(&web,json!({"paste":p.files,"dest":p.target,"cut":p.cut,"auto":automatic && (p.copy||p.cut)}));pending=Some(p);
 }
 Event::UserEvent(Msg::Finish(err))=>{
 review=None;
 running=false;busy.store(false,Relaxed);
 let clean=err.is_none() && ctl.failed.load(Relaxed)==0 && ctl.skipped.load(Relaxed)==0 && !ctl.is_stopped();
 show(&web,json!({"done":true,"error":err,"clean":clean,"exportable":clean && ctl.can_export()}));
 }
 Event::UserEvent(Msg::Cmd(v))=>{
 match v["cmd"].as_str().unwrap_or(""){
 "previewReminder"=>if !updates::preview() {warn(&web,"Windows is busy or a reminder is already visible. Try again later.")},
 cmd @ ("check"|"prefs"|"releases"|"refreshUpdates")=>show(&web,updates.handle(cmd,&v,settings.as_ref(),proxy)),
 "ready"=>{
 eprintln!("Hikyaku ready");
 let theme=settings.as_ref().and_then(|k|k.get_value::<String,_>("Theme").ok()).unwrap_or_default();
 show(&web,json!({"init":NAMES,"theme":theme,"args":args,"cores":thread::available_parallelism().map_or(1,usize::from)}));
 show(&web,updates.handle("tick",&Value::Null,settings.as_ref(),proxy));
 window.set_visible(true);
 }
 "theme"=>if let (Some(key),Some(t))=(&settings,v["theme"].as_str()){let _=key.set_value("Theme",&t);},
 "drag"=>{let _=window.drag_window();}
 "min"=>window.set_minimized(true),
 "max"=>window.set_maximized(!window.is_maximized()),
 "close"=>if running{warn(&web,"Stop the transfer before closing.")}else if waiting{show(&web,json!({"confirmExit":true}))}else{*flow=ControlFlow::Exit},
 "waiting"=>waiting=v["count"].as_u64().is_some_and(|n|n>0),
 "exitQueue" if !running=>*flow=ControlFlow::Exit,
 "shell"=>{
 automatic=v["on"]==true && v["auto"]==true;
 enabled.store(v["on"]==true,Relaxed);
 if !listening{listening=true;shell::listen(enabled.clone(),busy.clone(),move|p|{let _=proxy.send_event(match p{Ok(p)=>Msg::Paste(p),Err(e)=>Msg::Js(json!({"warn":e}))});});}
 }
 "dismiss"|"explorer" if !running=>{
 if let Some(p)=pending.take()&&v["cmd"]=="explorer"&&!shell::fallback(&p){warn(&web,"Clipboard or folder changed. Paste again in Explorer.")}
 busy.store(false,Relaxed);
 }
 "accept" if !running=>{
 accepted_paste=pending.take().filter(shell::current);
 let valid=accepted_paste.is_some();
 busy.store(false,Relaxed);
 show(&web,json!({"accepted":valid,"policy":v["policy"]}));
 }
 "clipboard"=>if let Some(p)=shell::clipboard(){show(&web,json!({"add":p.files}))}else{warn(&web,"Copy files in Explorer first.")},
 "pick"=>{
 thread::spawn(move||{
 let dialog=rfd::FileDialog::new();
 let msg=match v["kind"].as_str(){
 Some("manifest")=>dialog.pick_file().map(|p|json!({"manifest":p})),
 Some("destination")=>dialog.pick_folder().map(|p|json!({"dest":p})),
 Some("folder")=>dialog.pick_folders().map(|p|json!({"add":p})),
 _=>dialog.pick_files().map(|p|json!({"add":p}))
 };
 if let Some(m)=msg{let _=proxy.send_event(Msg::Js(m));}
 });
 }
 "jobs" if !running=>{
 let dir=jobs.clone();
 let before=v["before"].as_str().map(str::to_owned);
 let request=v["request"].as_u64();
 thread::spawn(move||{
 let result=dir.as_deref().ok_or_else(||std::io::Error::other("Local app data folder unavailable"))
    .and_then(|d|history_page(d,before.as_deref()));
 let data=match result {
    Ok(page)=>json!({"jobs":page.jobs,"older":page.older,"request":request}),
    Err(e)=>json!({"historyError":format!("Cannot read transfer history. {e}"),"request":request})
 };
 let _=proxy.send_event(Msg::Js(data));
 });}
 "start" | "recheck" | "inspect" if !running=>{
 let inspecting = v["cmd"]=="inspect";
 let audit = inspecting || v["cmd"]=="recheck";
 let Ok(job)=serde_json::from_value::<Job>(v["job"].clone())else{show(&web,json!({"done":true,"error":"Invalid transfer settings"}));return};
 pending=None;busy.store(true,Relaxed);running=true;
 ctl=Arc::new(Control::default());let c=ctl.clone();
 let dir=jobs.clone();
 let resume_id=v["resume"].as_str().map(str::to_owned);
 let revision=v["revision"].as_str().map(str::to_owned);
 let manifest=v["manifest"].as_str().map(PathBuf::from);
 let explorer=v["fromExplorer"]==true;
 let selection=accepted_paste.take().filter(|_|explorer);
 thread::spawn(move||{
 let result=std::panic::catch_unwind(||{
 let dir=dir.ok_or_else(||std::io::Error::other("Local app data folder unavailable"))?;
 if explorer && (audit || resume_id.is_some() || !selection.as_ref().is_some_and(|p|shell::matches_job(p,&job) && shell::current(p))) {
 return Err(std::io::Error::other("Clipboard or Explorer folder changed. Paste again."));
 }
 if let Some(path)=manifest {
 if explorer || audit || resume_id.is_some(){return Err(std::io::Error::other("Choose Test to check a manifest"))}
 verify_manifest(&job,&c,&path)
 }else if audit || resume_id.is_some() {
 let id=resume_id.ok_or_else(||std::io::Error::other("Missing verification record"))?;
 let revision=revision.ok_or_else(||std::io::Error::other("Reopen Recovery and review the transfer record."))?;
 let action=if inspecting {RecoveryAction::Inspect} else if audit {RecoveryAction::Recheck} else {RecoveryAction::Resume};
 reviewed_action(&dir,&id,&revision,action,&c)
 }else{run_interactive(&job,&c,&dir,&|rows|{
 let (tx,rx)=std::sync::mpsc::channel();
 let data=json!({"collisions":rows,"moving":matches!(job.mode,Mode::Move)});
 proxy.send_event(Msg::Review(data,tx)).map_err(|_|std::io::Error::other("Window closed"))?;
 let decision=rx.recv().map_err(|_|std::io::Error::other("Stopped"))?;
 if !matches!(decision,Conflict::Ask) && selection.as_ref().is_some_and(|p| !shell::current(p)) {
 return Err(std::io::Error::other("Clipboard or Explorer folder changed during review. Paste again."));
 }
 Ok(decision)
 })}
 }).map_err(|_|"Worker interrupted. Check the log.".to_string()).and_then(|v|v.map_err(|e|e.to_string()));
 let _=proxy.send_event(Msg::Finish(result.err()));
 });
 }
 "pause"=>ctl.set_paused(v["on"]==true),
 "resolve"=>if let Some(tx)=review.take(){
 let choice=match v["choice"].as_str(){Some("skip")=>Conflict::Skip,Some("both")=>Conflict::Both,Some("replace")=>Conflict::Replace,_=>Conflict::Ask};
 let _=tx.send(choice);
 },
 "cancel"=>{ctl.stop();review=None;},
 "stats"=>{
 let c=&ctl;let phase=c.current.lock().unwrap().clone();
 let start=v["offset"].as_u64().unwrap_or(0) as usize;
 let log=c.log.lock().unwrap();
 let rows=if v["rows"]==true{log.get(start..log.len().min(start.saturating_add(100))).unwrap_or_default()}else{&[]};
 let data=json!({"generation":v["generation"],"stats":{"phase":phase,"total":c.total.load(Relaxed),"count":c.count.load(Relaxed),"bytes":c.bytes.load(Relaxed),"reused":c.reused.load(Relaxed),"checked":c.checked.load(Relaxed),"workers":c.workers.load(Relaxed),"success":c.complete.load(Relaxed),"failed":c.failed.load(Relaxed),"skipped":c.skipped.load(Relaxed),"rows":rows,"offset":start,"size":log.len()}});
 drop(log);
 show(&web,data)
 }
 "manifestSave" if !running && ctl.can_export()=>{
 let c=ctl.clone();thread::spawn(move||{
 let ext=match v["algorithm"].as_str(){Some("SHA-256")=>"sha256",Some("SHA-512")=>"sha512",Some("BLAKE3")=>"b3",Some("MD5")=>"md5", _=>"txt"};
 if let Some(path)=rfd::FileDialog::new().set_file_name(format!("checksums.{ext}")).save_file(){
 let r=export_manifest(&c,&path);
 let _=proxy.send_event(Msg::Js(json!({"warn":match r{Ok(_)=>"Checksum list saved".to_owned(),Err(e)=>e.to_string()}})));
 }
 });}
 "save" if !running=>{
 let c=ctl.clone();thread::spawn(move||{
 if let Some(path)=rfd::FileDialog::new().set_file_name("Hikyaku-report.json").save_file(){
 let r=File::create_new(path).and_then(|mut f|{serde_json::to_writer_pretty(&mut f,&json!({"algorithm":v["algorithm"],"files":*c.log.lock().unwrap()}))?;f.sync_all()});
 let _=proxy.send_event(Msg::Js(json!({"warn":match r{Ok(_)=>"Report saved".to_owned(),Err(e)=>e.to_string()}})));
 }
 });
 }
 _=>()
 }
 }
 _=>()
 }
 });
}
