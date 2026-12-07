fn main() {
    println!("cargo::rerun-if-changed=assets/awakelion_viewer.ico");

    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/awakelion_viewer.ico");
        res.set("ProductName", "Awakelion Viewer");
        res.set("OriginalFilename", "awakelion-viewer.exe");
        res.set("InternalName", "awakelion-viewer");
        res.set(
            "FileDescription",
            "Awakelion Viewer — Real-time multi-protocol log and topic viewer",
        );
        res.compile()
            .expect("failed to compile Windows icon and version resources");
    }
}
