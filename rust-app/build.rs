fn main() {
    #[cfg(windows)]
    {
        let icon = std::path::Path::new("../assets/icon.ico");
        if icon.is_file() {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("../assets/icon.ico");
            res.set("ProductName", "Universal Android Profiler (UAP)");
            res.set("FileDescription", "Universal Android Profiler (UAP) - Zero-Root Android Telemetry & Optimizer");
            res.set("LegalCopyright", "Copyright (c) 2026 Timothy Kenneth");
            let _ = res.compile();
        }
    }
}
