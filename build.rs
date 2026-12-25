use std::{env, fs, path::PathBuf, process::Command};
include!("explorer/version.rs");

/// The small part that Explorer loads. Only Rust itself is needed for it, and
/// Hikyaku carries it inside, for whoever switches it on.
fn explorer_part() {
    println!("cargo:rerun-if-changed=explorer");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let mut names = Vec::new();
    entry(&mut names, 0, 0, 0, &[]);
    let about = version_info("Hikyaku in Explorer", "Hikyaku-Explorer", "Hikyaku-Explorer.dll");
    entry(&mut names, 16, 1, 0x30, &about);
    let (list, dll) = (out.join("explorer.res"), out.join("Hikyaku-Explorer.dll"));
    fs::write(&list, names).unwrap();
    let mut rustc = Command::new(env::var("RUSTC").unwrap());
    rustc.args(["--edition=2024", "--crate-type=cdylib", "--crate-name=hikyaku_explorer"]);
    rustc.arg(format!("--target={}", env::var("TARGET").unwrap()));
    for option in [
        "opt-level=s",
        "lto=yes",
        "codegen-units=1",
        "strip=symbols",
        "target-feature=+crt-static",
        "control-flow-guard=yes",
        // Libraries come from System32 only.
        "link-arg=/DEPENDENTLOADFLAG:0x800",
        "link-arg=/CETCOMPAT",
        "link-arg=/PDBALTPATH:none",
        // The same source gives the same file.
        "link-arg=/Brepro",
    ] {
        rustc.args(["-C", option]);
    }
    // Where it was built stays out of it.
    for place in ["USERPROFILE", "CARGO_MANIFEST_DIR"] {
        if let Ok(place) = env::var(place) {
            rustc.arg(format!("--remap-path-prefix={place}=."));
        }
    }
    rustc.args(["-A", "linker_messages", "-C"]).arg(format!("link-arg={}", list.display()));
    let made = rustc.arg("-o").arg(&dll).arg("explorer/lib.rs").status();
    assert!(made.unwrap().success(), "the part for Explorer did not build");
}

fn main() {
    explorer_part();
    println!("cargo:rerun-if-changed=native/legacy.cpp");
    println!("cargo:rerun-if-changed=vendor/HashLib4CPP");
    cc::Build::new()
        .cpp(true)
        .file("native/legacy.cpp")
        .flag("/EHsc")
        .flag("/std:c++14")
        .warnings(false)
        .compile("legacy");
    println!("cargo:rerun-if-changed=native/windows.cpp");
    println!("cargo:rerun-if-changed=native/updates.cpp");
    println!("cargo:rerun-if-changed=native/volume.cpp");
    println!("cargo:rerun-if-changed=native/bench.cpp");
    println!("cargo:rerun-if-changed=native/recycle.cpp");
    println!("cargo:rerun-if-changed=native/shortcut.cpp");
    println!("cargo:rerun-if-changed=assets/hikyaku.ico");
    cc::Build::new()
        .cpp(true)
        .file("native/windows.cpp")
        .file("native/updates.cpp")
        .file("native/volume.cpp")
        .file("native/bench.cpp")
        .file("native/recycle.cpp")
        .file("native/shortcut.cpp")
        .flag("/EHsc")
        .flag("/guard:cf")
        .flag("/std:c++17")
        .compile("native");
    for lib in [
        "ole32", "oleaut32", "uuid", "shell32", "user32", "gdi32", "winhttp",
    ] {
        println!("cargo:rustc-link-lib={lib}");
    }
    if std::path::Path::new("assets/hikyaku.ico").exists() {
        winresource::WindowsResource::new()
            .set_icon("assets/hikyaku.ico")
            .set("ProductName", "Hikyaku")
            .set("FileDescription", "Hikyaku · Verified file transfers")
            .set_manifest(MANIFEST)
            .compile()
            .unwrap();
    }
}
/// Runs as the signed-in person, never as administrator. Long paths are fine.
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application></compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
    <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
  </windowsSettings></application>
</assembly>"#;
