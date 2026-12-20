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
    println!("cargo:rerun-if-changed=assets/hikyaku.ico");
    cc::Build::new()
        .cpp(true)
        .file("native/windows.cpp")
        .flag("/std:c++17")
        .compile("native");
    for lib in ["ole32", "oleaut32", "uuid", "shell32", "user32"] {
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
