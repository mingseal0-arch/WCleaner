fn main() {
    println!("cargo:rerun-if-env-changed=WCLEANER_SKIP_RES");
    if std::env::var_os("WCLEANER_SKIP_RES").is_some() {
        return;
    }
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set("ProductName", "WCleaner")
            .set(
                "FileDescription",
                "WCleaner - Open-Source Windows Cleaner & Tweaker",
            )
            .set("CompanyName", "WCleaner Open Source")
            .set("OriginalFilename", "WCleaner.exe")
            .set("InternalName", "WCleaner")
            .set("LegalCopyright", "Copyright (c) 2026 WCleaner Contributors")
            .set_manifest_file("app.manifest");

        let icon_path = "assets/AppIcon.ico";
        if std::path::Path::new(icon_path).exists() {
            res.set_icon(icon_path);
        }

        if let Err(e) = res.compile() {
            panic!("Failed to compile Windows resources: {}", e);
        }
    }
}
