//! Isolated WebView2 check. Never dispatch commands to the real transfer or settings handlers.
use super::*;
use std::{
    os::windows::process::CommandExt,
    process::Command,
    ptr::null_mut,
    sync::mpsc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tao::platform::windows::{EventLoopBuilderExtWindows, WindowExtWindows};
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
use wry::WebViewBuilderExtWindows;

// UI Automation calls must run outside the window's message thread.
fn wait_for<T>(mut result: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = result() {
            return value;
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "Window test timed out"
        );
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn check_controls(hwnd: HWND, labels: &[&str]) {
    assert_eq!(unsafe { IsWindowVisible(hwnd) }, 0);
    // A hidden top-level HWND can expose an empty UIA tree. Start inside the
    // embedded renderer instead, using only descendants of our test host.
    unsafe extern "system" fn collect(child: HWND, data: isize) -> i32 {
        let mut name = [0u16; 128];
        let n = unsafe { GetClassNameW(child, name.as_mut_ptr(), name.len() as i32) };
        let class = String::from_utf16_lossy(&name[..n as usize]);
        if class == "Chrome_RenderWidgetHostHWND" {
            unsafe { *(data as *mut HWND) = child };
            return 0;
        }
        1
    }
    let mut renderer: HWND = null_mut();
    unsafe { EnumChildWindows(hwnd, Some(collect), (&mut renderer as *mut HWND) as isize) };
    assert!(!renderer.is_null() && unsafe { IsChild(hwnd, renderer) } != 0);
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(renderer, &mut pid) };
    let powershell = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut child = Command::new(powershell)
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("../tests/controls.ps1"),
        ])
        .env("HIKYAKU_TEST_WINDOW", (renderer as usize).to_string())
        .env("HIKYAKU_TEST_PID", pid.to_string())
        .env("HIKYAKU_TEST_LABELS", labels.join("|"))
        .spawn()
        .unwrap();
    assert!(
        wait_for(|| child.try_wait().unwrap()).success(),
        "UIA {labels:?}"
    );
}

#[test]
#[ignore = "requires WebView2 and Windows UI Automation, uses a fresh local test profile"]
fn hidden_webview() {
    exercise_window(false, false);
}

#[test]
#[ignore = "visible isolated conflict sample for manual screen reader testing"]
fn narrator_sample() {
    exercise_window(true, false);
}

#[test]
#[ignore = "visible isolated Recovery sample for manual screen reader testing"]
fn narrator_recovery() {
    exercise_window(true, true);
}

fn exercise_window(visible: bool, recovery: bool) {
    let events = EventLoopBuilder::<Msg>::with_user_event()
        .with_any_thread(true)
        .build();
    let window = window_builder()
        .with_visible(false)
        .with_focused(visible)
        .with_focusable(visible)
        .with_skip_taskbar(!visible)
        .build(&events)
        .unwrap();
    let hwnd = window.hwnd() as HWND;
    let profile = std::env::current_dir().unwrap().join("local").join(format!(
        "webview-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&profile).unwrap();
    let mut context = wry::WebContext::new(Some(profile));
    let (tx, rx) = mpsc::channel();
    let web = WebViewBuilder::new_with_web_context(&mut context)
        .with_html(window_html())
        .with_focused(visible)
        .with_additional_browser_args("--force-renderer-accessibility")
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_ipc_handler(move |req| {
            if let Ok(v) = serde_json::from_str::<Value>(req.body()) {
                let _ = tx.send(v);
            }
        })
        .build(&window)
        .unwrap();
    let next = |name: &str| wait_for(|| rx.try_iter().find(|v| v["cmd"] == name));
    next("ready");
    show(
        &web,
        json!({"init":NAMES,"theme":"pine","args":[],"cores":8}),
    );
    let run = |js: &str| {
        web.evaluate_script(&format!(
            r#"
            (()=>{{try {{
                const check = (ok,msg) => {{if(!ok) throw Error(msg)}};
                {js}
                send("tested",{{scale:devicePixelRatio,width:innerWidth,height:innerHeight}});
            }}catch(e){{send("tested",{{error:String(e)}})}}}})()
        "#
        ))
        .unwrap();
        let v = next("tested");
        assert!(v["error"].is_null(), "{v}");
        println!("{v}");
    };
    if visible {
        window.set_title("Hikyaku - Narrator sample");
        window.set_visible(true);
        window.set_focus();
        web.focus().unwrap();
        if recovery {
            run(r#"
                const names=["draft.txt","report.txt","documents\\".repeat(28)+"finish.txt"];
                receive({jobs:names.map((name,i)=>({
                    id:"1-"+i+".job",files:2,completed:1,recheck:i!==0,inspectable:i===0,
                    job:{mode:"copy",sources:["C:\\sample\\"+name],destination:"D:\\safe",
                        algorithm:"BLAKE3",conflict:"skip",workers:1}
                }))});
                const sequence=["jobInspect0","jobAction0","jobAction1","jobAction2"];
                let step=0;
                function advance() {
                    if(!by("jobs").open || by("confirm").open) return send("sampleEnd");
                    if(step===sequence.length) return send("sampleEnd");
                    if(!document.hasFocus()) return setTimeout(advance,250);
                    const id=sequence[step++];
                    by(id).focus();
                    if(document.activeElement===by(id)) send("sampleFocus",{id});
                    setTimeout(advance,step===sequence.length ? 30000 : 9500);
                }
                setTimeout(advance,2000);
            "#);
            let start = Instant::now();
            let mut observed = Vec::new();
            for _ in 0..5 {
                let tick = Instant::now();
                if wait_for(|| {
                    for v in rx.try_iter() {
                        match v["cmd"].as_str() {
                            Some("sampleEnd" | "close") => return Some(true),
                            Some("sampleFocus") => {
                                println!(
                                    "Recovery focus at {:.1}s: {}",
                                    start.elapsed().as_secs_f32(),
                                    v["id"]
                                );
                                observed.push(v["id"].as_str().unwrap().to_owned());
                            }
                            _ => {}
                        }
                    }
                    (tick.elapsed() >= Duration::from_secs(20)).then_some(false)
                }) {
                    break;
                }
            }
            assert_eq!(
                observed,
                ["jobInspect0", "jobAction0", "jobAction1", "jobAction2"]
            );
            return;
        }
        run(r#"
            receive({add:["C:\\sample\\Narrator sample.txt"]});
            receive({dest:"D:\\sample"});
            by("go").click();
            receive({collisions:[{source:"C:\\sample\\Narrator sample.txt",target:"D:\\sample\\Narrator sample.txt",incoming:4,existing:7}]});
            check(document.activeElement.dataset.choice==="cancel","Cancel focus");
            const options = [...document.querySelectorAll("[data-choice]")];
            let index = 0;
            let previous = "";
            setInterval(()=>{
                if (!by("conflicts").open) return;
                const choice = document.hasFocus() ? document.activeElement.dataset.choice : "inactive";
                if (choice !== previous) {
                    previous = choice;
                    send("sampleFocus", {choice});
                }
            }, 150);
            setInterval(()=>{
                if (document.hasFocus() && by("conflicts").open) {
                    options[++index % options.length].focus();
                }
            }, 3800);
        "#);
        // The IPC receiver has no production handlers. Leave on any choice
        // or after two minutes even if the desktop becomes unavailable.
        let mut observed = std::collections::BTreeSet::new();
        for _ in 0..6 {
            let start = Instant::now();
            if wait_for(|| {
                for v in rx.try_iter() {
                    match v["cmd"].as_str() {
                        Some("close" | "resolve" | "cancel") => return Some(true),
                        Some("sampleFocus") => {
                            println!(
                                "Sample focus at {:.1}s: {}",
                                start.elapsed().as_secs_f32(),
                                v["choice"]
                            );
                            if let Some(choice @ ("cancel" | "skip" | "replace" | "both")) =
                                v["choice"].as_str()
                            {
                                observed.insert(choice.to_owned());
                            }
                        }
                        _ => {}
                    }
                }
                (start.elapsed() >= Duration::from_secs(20)).then_some(observed.len() == 4)
            }) {
                break;
            }
        }
        assert_eq!(
            observed.len(),
            4,
            "Missing control focus, observed {observed:?}"
        );
        return;
    }
    run(r#"
        check(by("shell").value==="off","Explorer enabled");
        check(by("algorithm").value==="BLAKE3","Verification");
        by("gear").click();
        for(const name of ["pine","dusk","snow"]){
            const button=document.querySelector('[data-theme="'+name+'"]');
            button.click();
            check(document.body.className===name && button.getAttribute("aria-pressed")==="true",name);
            check(by("settings").scrollWidth<=by("settings").clientWidth,"Settings clipped");
            by("updatesOpen").click();
            check(by("updates").open && by("updates").scrollWidth<=by("updates").clientWidth,"Updates clipped");
            receive({updates:{automatic:false,reminders:false,version:"0.2.0",checked:0,
                storageError:"Unrecognized update settings. The saved record was left intact."}});
            check(!by("settingsWarning").hidden && by("remind").disabled && !by("checkNow").disabled,"Opt-out");
            check(by("updates").scrollWidth<=by("updates").clientWidth,"Warning clipped");
            by("updatesClose").click();
        }
    "#);
    check_controls(hwnd, &["Pine", "Dusk", "Snow", "Check for updates", "Done"]);
    run(r#"
        by("settings").close();
        receive({add:["C:\\fixture\\a.txt"]});
        receive({dest:"D:\\fixture"});
        by("go").click();
        receive({collisions:[{source:"C:\\fixture\\a.txt",target:"D:\\fixture\\a.txt",incoming:4,existing:7}]});
        check(by("conflicts").open && document.activeElement.dataset.choice==="cancel","Cancel focus");
    "#);
    check_controls(
        hwnd,
        &["Cancel", "Skip existing", "Replace & back up", "Keep both"],
    );
    run(r#"
        document.querySelector('[data-choice="cancel"]').click();
        receive({done:true,error:"Stopped"});
        receive({stats:{phase:["",""],offset:0,rows:[],bytes:0,total:4,checked:0,
            count:1,success:0,skipped:0,failed:0,workers:1,size:0,reused:0}});
        check(by("announcement").textContent==="Transfer stopped","Completion announcement");
    "#);
    check_controls(hwnd, &["File report", "New transfer", "Transfer progress"]);
    run(r#"
        by("again").click();
        receive({older:"1-1.job",jobs:["first","last"].map((name,i)=>({
            id:"1-"+i+".job",files:1,completed:0,recheck:i===1,inspectable:i===0,
            job:{mode:"copy",sources:["C:\\fixture\\"+"long-path\\".repeat(32)+name+".txt"],destination:"D:\\fixture",
                algorithm:"BLAKE3",conflict:"skip",workers:1}
        }))});
        check(by("jobs").open,"Recovery");
    "#);
    check_controls(
        hwnd,
        &[
            "Inspect",
            "Resume",
            "Recheck",
            "Search loaded transfers",
            "Filter transfers",
            "Load older transfers",
        ],
    );
    run(r#"
        by("jobInspect0").click();
        check(by("explain").textContent.includes("first.txt"),"Full path");
        check(by("confirm").open && document.activeElement.textContent==="Go back","Safe focus");
    "#);
    check_controls(hwnd, &["Go back", "Continue"]);
    assert_eq!(unsafe { IsWindowVisible(hwnd) }, 0);
}
