fn main() {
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
