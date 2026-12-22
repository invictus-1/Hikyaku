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
    println!("cargo:rerun-if-changed=assets/hikyaku.ico");
    cc::Build::new()
        .cpp(true)
        .file("native/windows.cpp")
        .file("native/updates.cpp")
        .file("native/volume.cpp")
        .file("native/bench.cpp")
        .file("native/recycle.cpp")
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
            .compile()
            .unwrap();
    }
}
