fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "Feeling Cut");
        res.set("FileDescription", "Feeling Cut");
        res.set("ProductVersion", "1.0.0");
        res.set("FileVersion", "1.0.0");
        res.set("OriginalFilename", "Feeling Cut.exe");
        let _ = res.compile();
    }
}
