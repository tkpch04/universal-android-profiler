use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const FAILURE_MARKERS: &[&str] = &[
    "SecurityException",
    "Failure [",
    "Exception occurred while executing",
    "Unknown package",
    "error: device",
    "error: more than one device",
    "error: closed",
    "inaccessible or not found",
];

#[derive(Debug, Clone)]
pub struct AdbResult {
    pub ok: bool,
    pub returncode: i32,
    pub stdout: String,
    pub stderr: String,
}

impl AdbResult {
    pub fn combined(&self) -> String {
        match (self.stdout.is_empty(), self.stderr.is_empty()) {
            (false, false) => format!("{}\n{}", self.stdout, self.stderr),
            (false, true) => self.stdout.clone(),
            (true, false) => self.stderr.clone(),
            (true, true) => String::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct DeviceEntry {
    pub serial: String,
    pub state: String,
    pub model: String,
    pub product: String,
}

impl DeviceEntry {
    pub fn is_wireless(&self) -> bool {
        self.serial.contains(':') || self.serial.contains("._adb-tls-connect.")
    }

    pub fn transport_tag(&self) -> &'static str {
        if self.is_wireless() { "Wi-Fi" } else { "USB" }
    }

    pub fn display_name(&self) -> String {
        let label = if !self.model.is_empty() {
            &self.model
        } else if !self.product.is_empty() {
            &self.product
        } else {
            &self.serial
        };
        if self.state != "device" {
            format!("[{}] {} ({}) [{}]", self.transport_tag(), label, self.serial, self.state)
        } else {
            format!("[{}] {} ({})", self.transport_tag(), label, self.serial)
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct DeviceInfo {
    pub serial: String,
    pub brand: String,
    pub codename: String,
    pub model: String,
    pub android_version: String,
    pub hyperos_version: String,
    pub is_hyperos: bool,
    pub soc: String,
    pub max_refresh_hz: u32,
    pub battery_level: Option<i32>,
    pub battery_temp_c: Option<f32>,
    pub battery_health: String,
    pub battery_status: String,
    pub storage_summary: String,
    pub settings: HashMap<String, String>,
}

pub fn find_adb_binary(custom: Option<&str>) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(p) = custom {
        if !p.trim().is_empty() {
            candidates.push(PathBuf::from(p));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("adb").join("adb.exe"));
            candidates.push(dir.join("platform-tools").join("adb.exe"));
            candidates.push(dir.join("adb.exe"));
        }
    }
    // Prefer modern platform-tools over legacy C:\Windows\adb.exe (v40)
    candidates.push(PathBuf::from(r"C:\adb\adb.exe"));
    candidates.push(PathBuf::from(r"C:\platform-tools\adb.exe"));
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        candidates.push(
            PathBuf::from(local)
                .join("Android")
                .join("Sdk")
                .join("platform-tools")
                .join("adb.exe"),
        );
    }
    if let Ok(path_env) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_env) {
            let p = dir.join("adb.exe");
            if p.is_file() {
                candidates.push(p);
            }
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

fn has_failure_marker(stdout: &str, stderr: &str) -> bool {
    let combined = format!("{}\n{}", stdout, stderr);
    FAILURE_MARKERS.iter().any(|m| combined.contains(m))
}

#[derive(Debug, Clone)]
pub struct AdbClient {
    pub adb_path: Option<PathBuf>,
    pub serial: Option<String>,
}

impl AdbClient {
    pub fn new(custom_path: Option<&str>) -> Self {
        Self {
            adb_path: find_adb_binary(custom_path),
            serial: None,
        }
    }

    pub fn short_path_label(&self) -> String {
        match &self.adb_path {
            Some(p) => {
                let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("adb.exe");
                let parent = p
                    .parent()
                    .and_then(|d| d.file_name())
                    .and_then(|s| s.to_str())
                    .unwrap_or("");
                if parent.is_empty() {
                    format!("ADB: {}", name)
                } else {
                    format!("ADB: {}\\{}", parent, name)
                }
            }
            None => "ADB not found".to_string(),
        }
    }

    fn base_cmd(&self, use_serial: bool) -> Option<Command> {
        let bin = self.adb_path.as_ref()?;
        let mut cmd = Command::new(bin);
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        if use_serial {
            if let Some(s) = &self.serial {
                cmd.arg("-s").arg(s);
            }
        }
        Some(cmd)
    }

    pub fn run(&self, args: &[&str], use_serial: bool) -> AdbResult {
        let Some(mut cmd) = self.base_cmd(use_serial) else {
            return AdbResult {
                ok: false,
                returncode: -1,
                stdout: String::new(),
                stderr: "ADB binary not found. Place adb.exe next to UAP or in C:\\adb.".into(),
            };
        };
        cmd.args(args);
        match cmd.output() {
            Ok(out) => {
                let code = out.status.code().unwrap_or(-1);
                let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                let ok = code == 0 && !has_failure_marker(&stdout, &stderr);
                AdbResult {
                    ok,
                    returncode: code,
                    stdout,
                    stderr,
                }
            }
            Err(e) => AdbResult {
                ok: false,
                returncode: -1,
                stdout: String::new(),
                stderr: e.to_string(),
            },
        }
    }

    pub fn shell(&self, shell_args: &[&str]) -> AdbResult {
        let mut args = Vec::with_capacity(shell_args.len() + 1);
        args.push("shell");
        args.extend_from_slice(shell_args);
        self.run(&args, true)
    }

    pub fn list_devices(&self) -> Result<Vec<DeviceEntry>, String> {
        let res = self.run(&["devices", "-l"], false);
        if res.returncode != 0 {
            return Err(if !res.stderr.is_empty() {
                res.stderr
            } else {
                "Failed to query ADB devices.".into()
            });
        }
        Ok(parse_devices_output(&res.stdout))
    }

    pub fn get_prop(&self, prop: &str) -> String {
        let res = self.shell(&["getprop", prop]);
        if res.ok { res.stdout } else { String::new() }
    }

    pub fn get_setting(&self, ns: &str, key: &str) -> String {
        let res = self.shell(&["settings", "get", ns, key]);
        if !res.ok {
            "unknown".into()
        } else if res.stdout.is_empty() {
            "null".into()
        } else {
            res.stdout
        }
    }

    pub fn probe_setup_flags(&self, is_hyperos: bool) -> (bool, bool) {
        if self.serial.is_none() {
            return (false, false);
        }
        let res = self.shell(&[
            "echo \"SEC=$(getprop persist.security.adbinput 2>/dev/null)\"; echo \"WIFI=$(settings get global adb_wifi_enabled 2>/dev/null)\"",
        ]);
        let mut sec = !is_hyperos;
        let mut wifi = false;
        if res.ok {
            for line in res.stdout.lines() {
                if let Some(v) = line.strip_prefix("SEC=") {
                    if v.trim() == "1" {
                        sec = true;
                    }
                } else if let Some(v) = line.strip_prefix("WIFI=") {
                    if v.trim() == "1" {
                        wifi = true;
                    }
                }
            }
        }
        (sec, wifi)
    }

    pub fn detect_max_refresh_hz(&self) -> u32 {
        let res = self.shell(&["dumpsys display 2>/dev/null | grep -E 'fps=|vsyncRate' | head -n 20"]);
        if res.ok {
            let mut max_hz: u32 = 60;
            for tok in res.stdout.split(|c: char| !c.is_ascii_digit() && c != '.') {
                if let Ok(v) = tok.parse::<f32>() {
                    let r = v.round() as u32;
                    if matches!(r, 60 | 90 | 120 | 144 | 165) && r > max_hz {
                        max_hz = r;
                    }
                }
            }
            if max_hz >= 60 {
                return max_hz;
            }
        }
        120
    }

    pub fn get_device_info(&self) -> DeviceInfo {
        let mut info = DeviceInfo {
            serial: self.serial.clone().unwrap_or_default(),
            brand: "-".into(),
            codename: "-".into(),
            model: "Not connected".into(),
            android_version: "-".into(),
            hyperos_version: "-".into(),
            soc: "-".into(),
            max_refresh_hz: 120,
            battery_health: "-".into(),
            battery_status: "-".into(),
            storage_summary: "-".into(),
            ..Default::default()
        };
        if self.serial.is_none() {
            return info;
        }

        let first_prop = |keys: &[&str]| {
            keys.iter()
                .map(|k| self.get_prop(k))
                .find(|v| !v.is_empty())
                .unwrap_or_default()
        };

        let brand = first_prop(&["ro.product.brand"]);
        if !brand.is_empty() { info.brand = brand; }
        let codename = first_prop(&["ro.product.device"]);
        if !codename.is_empty() { info.codename = codename; }
        let (market, model) = (self.get_prop("ro.product.marketname"), self.get_prop("ro.product.model"));
        info.model = match (market.is_empty(), model.is_empty()) {
            (false, false) if !market.eq_ignore_ascii_case(&model) => format!("{} ({})", market, model),
            (false, _) => market,
            (_, false) => model,
            _ => "Android Device".into(),
        };

        let andr = first_prop(&["ro.build.version.release"]);
        if !andr.is_empty() { info.android_version = andr; }
        let hos = first_prop(&["ro.mi.os.version.name", "ro.miui.ui.version.name"]);
        info.is_hyperos = !hos.is_empty() || matches!(info.brand.to_lowercase().as_str(), "xiaomi" | "poco" | "redmi");
        let inc = self.get_prop("ro.build.version.incremental");
        info.hyperos_version = match (!hos.is_empty(), !inc.is_empty()) {
            (true, true) => format!("HyperOS {} ({})", hos, inc),
            (true, false) => format!("HyperOS {}", hos),
            (false, true) => format!("Android {} ({})", info.android_version, inc),
            (false, false) => format!("Android {}", info.android_version),
        };
        let soc = first_prop(&["ro.soc.model", "ro.board.platform", "ro.hardware"]);
        if !soc.is_empty() { info.soc = soc; }
        info.max_refresh_hz = self.detect_max_refresh_hz();

        // Battery
        let bat = self.shell(&["dumpsys", "battery"]);
        if bat.ok {
            for line in bat.stdout.lines() {
                if let Some((k, v)) = line.split_once(':') {
                    let k = k.trim();
                    let v = v.trim();
                    match k {
                        "level" => info.battery_level = v.parse::<i32>().ok(),
                        "temperature" => {
                            if let Ok(t) = v.parse::<f32>() {
                                info.battery_temp_c = Some((t / 10.0 * 10.0).round() / 10.0);
                            }
                        }
                        "health" => {
                            info.battery_health = match v {
                                "2" => "Good",
                                "3" => "Overheat",
                                "4" => "Dead",
                                "5" => "Over Voltage",
                                "7" => "Cold",
                                _ => "Unknown",
                            }
                            .into();
                        }
                        "status" => {
                            info.battery_status = match v {
                                "2" => "Charging",
                                "3" => "Discharging",
                                "4" => "Not Charging",
                                "5" => "Full",
                                _ => "Unknown",
                            }
                            .into();
                        }
                        _ => {}
                    }
                }
            }
        }

        // Storage
        let df = self.shell(&["df", "-h", "/data"]);
        if df.ok {
            if let Some(last) = df.stdout.lines().rfind(|l| !l.trim().is_empty()) {
                let cols: Vec<&str> = last.split_whitespace().collect();
                if cols.len() >= 5 {
                    info.storage_summary = format!("{} / {} ({} used)", cols[2], cols[1], cols[4]);
                }
            }
        }

        // Live settings readback
        for (ns, key) in [
            ("system", "min_refresh_rate"),
            ("system", "peak_refresh_rate"),
            ("system", "user_refresh_rate"),
            ("global", "window_animation_scale"),
            ("global", "transition_animation_scale"),
            ("global", "animator_duration_scale"),
            ("global", "disable_window_blurs"),
            ("global", "cached_apps_freezer"),
            ("global", "ram_expand_size"),
        ] {
            info.settings.insert(key.into(), self.get_setting(ns, key));
        }

        let all_res = self.shell(&["pm", "list", "packages"]);
        let dis_res = self.shell(&["pm", "list", "packages", "-d"]);
        if all_res.ok {
            let mut msa = "Removed".to_string();
            for pkg in ["com.miui.msa.global", "com.miui.systemAdSolution"] {
                let needle = format!("package:{}", pkg);
                if dis_res.ok && dis_res.stdout.lines().any(|l| l.trim() == needle) {
                    msa = format!("Disabled ({})", pkg);
                    break;
                }
                if all_res.stdout.lines().any(|l| l.trim() == needle) {
                    msa = format!("Active ({})", pkg);
                    break;
                }
            }
            info.settings.insert("msa_status".into(), msa);
        }

        info
    }

    pub fn enable_tcpip(&self, port: u16) -> AdbResult {
        let p = port.to_string();
        self.run(&["tcpip", &p], true)
    }

    pub fn detect_wifi_ip(&self) -> Option<String> {
        // 1. Prefer clean IPv4 on wlan0
        let r4 = self.shell(&["ip -4 -o addr show wlan0 2>/dev/null || ip route 2>/dev/null"]);
        if r4.ok {
            for line in r4.stdout.lines() {
                if let Some(idx) = line.find("inet ") {
                    let tok = line[idx + 5..].split_whitespace().next().unwrap_or("");
                    let ip = tok.split('/').next().unwrap_or("").trim();
                    if !ip.is_empty() && !ip.starts_with("127.") {
                        return Some(ip.to_string());
                    }
                }
                if line.contains("wlan0") {
                    if let Some(idx) = line.find("src ") {
                        let ip = line[idx + 4..].split_whitespace().next().unwrap_or("").trim();
                        if !ip.is_empty() && !ip.starts_with("127.") {
                            return Some(ip.to_string());
                        }
                    }
                }
            }
        }
        // 2. Fallback to global IPv6 on wlan0 (bracketed automatically on connect)
        let r6 = self.shell(&["ip -6 -o addr show wlan0 scope global 2>/dev/null"]);
        if r6.ok {
            for line in r6.stdout.lines() {
                if let Some(idx) = line.find("inet6 ") {
                    let tok = line[idx + 6..].split_whitespace().next().unwrap_or("");
                    let ip = tok.split('/').next().unwrap_or("").trim();
                    if !ip.is_empty() && !ip.starts_with("fe80") {
                        return Some(ip.to_string());
                    }
                }
            }
        }
        None
    }

    pub fn connect_wireless(&self, ip_port: &str) -> AdbResult {
        let raw = ip_port.trim();
        let target = if raw.starts_with('[') {
            if raw.contains("]:") {
                raw.to_string()
            } else {
                format!("{}:5555", raw)
            }
        } else if raw.matches(':').count() > 1 {
            // Bare IPv6 address -> wrap in brackets for adb connect [ipv6]:5555
            format!("[{}]:5555", raw)
        } else if raw.contains(':') {
            raw.to_string()
        } else {
            format!("{}:5555", raw)
        };
        self.run(&["connect", &target], false)
    }

    pub fn pair_wireless(&self, addr: &str, code: &str) -> AdbResult {
        self.run(&["pair", addr.trim(), code.trim()], false)
    }

    pub fn mdns_services(&self) -> Vec<(String, String, String)> {
        let res = self.run(&["mdns", "services"], false);
        if res.ok { parse_mdns_services(&res.stdout) } else { Vec::new() }
    }

    pub fn install_apk(&self, apk_path: &Path) -> AdbResult {
        let p = apk_path.to_string_lossy().to_string();
        self.run(&["install", "-r", &p], true)
    }

    pub fn reboot(&self, mode: &str) -> AdbResult {
        if mode.is_empty() || mode == "system" {
            self.run(&["reboot"], true)
        } else {
            self.run(&["reboot", mode], true)
        }
    }

    pub fn whitelist_doze(&self, pkg: &str) -> AdbResult {
        let arg = format!("+{}", pkg.trim());
        self.shell(&["dumpsys", "deviceidle", "whitelist", &arg])
    }

    pub fn exit_dev_mode(&self) -> AdbResult {
        // Run all 3 flags in one atomic phone-side shell command so turning off adb_enabled
        // doesn't cut off the remaining flags mid-flight.
        let res = self.shell(&[
            "settings put global adb_wifi_enabled 0; settings put global development_settings_enabled 0; settings put global adb_enabled 0",
        ]);
        let _ = self.run(&["disconnect"], false);
        res
    }

    pub fn capture_screenshot(&self, dest: &Path) -> Result<String, String> {
        let Some(mut cmd) = self.base_cmd(true) else {
            return Err("ADB binary not found.".into());
        };
        cmd.args(["exec-out", "screencap", "-p"]);
        let out = cmd.output().map_err(|e| e.to_string())?;
        if !out.status.success() || !out.stdout.starts_with(&[0x89, b'P', b'N', b'G']) {
            return Err("Failed to capture PNG screenshot from device.".into());
        }
        std::fs::write(dest, &out.stdout).map_err(|e| e.to_string())?;
        Ok(dest.display().to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag: String,
    pub zip_url: Option<String>,
    pub html_url: String,
}

pub fn parse_github_release_json(body: &str, repo: &str) -> Result<ReleaseInfo, String> {
    let v: serde_json::Value = serde_json::from_str(body)
        .map_err(|_| "No published GitHub release found yet (or offline).".to_string())?;
    let Some(tag) = v.get("tag_name").and_then(|t| t.as_str()) else {
        if let Some(msg) = v.get("message").and_then(|m| m.as_str()) {
            return Err(format!("GitHub API: {}", msg));
        }
        return Err("Unable to parse release metadata.".into());
    };
    let html_url = v
        .get("html_url")
        .and_then(|u| u.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("https://github.com/{}/releases/tag/{}", repo, tag));

    let expected_prefix = format!("https://github.com/{}/releases/download/", repo);
    let zip_url = v
        .get("assets")
        .and_then(|a| a.as_array())
        .and_then(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let name = item.get("name").and_then(|n| n.as_str())?;
                    let url = item.get("browser_download_url").and_then(|u| u.as_str())?;
                    let low = name.to_lowercase();
                    if low.ends_with(".zip") && low.contains("windows") && url.starts_with(&expected_prefix) {
                        Some(url.to_string())
                    } else {
                        None
                    }
                })
                .next()
        });

    Ok(ReleaseInfo {
        tag: tag.to_string(),
        zip_url,
        html_url,
    })
}

pub fn parse_release_tag_from_url(effective_url: &str, repo: &str) -> Option<String> {
    let prefix = format!("https://github.com/{}/releases/tag/", repo);
    let rest = effective_url.trim().strip_prefix(&prefix)?;
    let tag = rest.split(['?', '#', '/']).next()?.trim();
    (!tag.is_empty()).then(|| tag.to_string())
}

pub fn parse_windows_zip_from_expanded_assets(html: &str, repo: &str) -> Option<String> {
    let needle = format!("/{}/releases/download/", repo);
    for part in html.split(&needle).skip(1) {
        let path = part.split(['"', '\'', '<', '>', ' ']).next()?;
        let low = path.to_lowercase();
        if low.ends_with(".zip") && low.contains("windows") {
            return Some(format!("https://github.com{}{}", needle, path));
        }
    }
    None
}

fn check_github_release_via_redirect(repo: &str) -> Result<ReleaseInfo, String> {
    let latest_url = format!("https://github.com/{}/releases/latest", repo);
    let mut cmd = Command::new("curl.exe");
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.args([
        "-sSLI",
        "-m",
        "10",
        "-H",
        "User-Agent: Universal-Android-Profiler",
        "-o",
        if cfg!(windows) { "NUL" } else { "/dev/null" },
        "-w",
        "%{url_effective}",
        &latest_url,
    ]);
    let out = cmd.output().map_err(|e| format!("Network check failed: {}", e))?;
    let eff = String::from_utf8_lossy(&out.stdout);
    let tag = parse_release_tag_from_url(&eff, repo)
        .ok_or_else(|| "No published GitHub release found yet (or offline).".to_string())?;
    let html_url = format!("https://github.com/{}/releases/tag/{}", repo, tag);

    let assets_url = format!("https://github.com/{}/releases/expanded_assets/{}", repo, tag);
    let mut acmd = Command::new("curl.exe");
    #[cfg(windows)]
    acmd.creation_flags(CREATE_NO_WINDOW);
    acmd.args([
        "-sSL",
        "-m",
        "10",
        "-H",
        "User-Agent: Universal-Android-Profiler",
        &assets_url,
    ]);
    let zip_url = acmd
        .output()
        .ok()
        .and_then(|o| parse_windows_zip_from_expanded_assets(&String::from_utf8_lossy(&o.stdout), repo));

    Ok(ReleaseInfo { tag, zip_url, html_url })
}

pub fn check_github_latest_release(repo: &str) -> Result<ReleaseInfo, String> {
    // Prefer redirect + expanded_assets (immune to GitHub's 60 req/hr unauthenticated API limit on shared CGNAT IPs)
    if let Ok(info) = check_github_release_via_redirect(repo) {
        return Ok(info);
    }

    let url = format!("https://api.github.com/repos/{}/releases/latest", repo);
    let mut cmd = Command::new("curl.exe");
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.args([
        "-sS",
        "-m",
        "10",
        "-H",
        "Accept: application/vnd.github+json",
        "-H",
        "User-Agent: Universal-Android-Profiler",
        &url,
    ]);
    let out = cmd.output().map_err(|e| format!("Network check failed: {}", e))?;
    let body = String::from_utf8_lossy(&out.stdout);
    parse_github_release_json(&body, repo)
}

/// Downloads the official GitHub Release Windows ZIP, extracts it to `%TEMP%`,
/// and returns the directory containing the verified `UAP.exe`.
pub fn download_and_stage_update(repo: &str, tag: &str, zip_url: &str) -> Result<PathBuf, String> {
    let expected_prefix = format!("https://github.com/{}/releases/download/", repo);
    if !zip_url.starts_with(&expected_prefix) || !zip_url.to_lowercase().ends_with(".zip") {
        return Err("Refused untrusted update download URL.".into());
    }

    let safe_tag: String = tag
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-' || *c == '_')
        .collect();
    let stage_root = std::env::temp_dir().join(format!("uap_update_{}_{}", safe_tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&stage_root);
    std::fs::create_dir_all(&stage_root).map_err(|e| format!("Failed to create temp folder: {}", e))?;

    let zip_path = stage_root.join("release.zip");
    let extract_dir = stage_root.join("extracted");
    std::fs::create_dir_all(&extract_dir).map_err(|e| format!("Failed to create extract folder: {}", e))?;

    let mut dl = Command::new("curl.exe");
    #[cfg(windows)]
    dl.creation_flags(CREATE_NO_WINDOW);
    dl.args([
        "-fSL",
        "--connect-timeout",
        "15",
        "--max-time",
        "180",
        "-H",
        "User-Agent: Universal-Android-Profiler",
        "-o",
        &zip_path.to_string_lossy(),
        zip_url,
    ]);
    let dl_out = dl.output().map_err(|e| format!("Download failed to start: {}", e))?;
    if !dl_out.status.success() || !zip_path.is_file() {
        let err = String::from_utf8_lossy(&dl_out.stderr).trim().to_string();
        let _ = std::fs::remove_dir_all(&stage_root);
        return Err(if err.is_empty() {
            "Failed to download release ZIP from GitHub.".into()
        } else {
            format!("Download failed: {}", err)
        });
    }

    let ps_script = format!(
        "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
        zip_path.to_string_lossy().replace('\'', "''"),
        extract_dir.to_string_lossy().replace('\'', "''"),
    );
    let mut ex = Command::new("powershell.exe");
    #[cfg(windows)]
    ex.creation_flags(CREATE_NO_WINDOW);
    ex.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps_script]);
    let ex_out = ex.output().map_err(|e| format!("Extraction failed: {}", e))?;
    if !ex_out.status.success() {
        let err = String::from_utf8_lossy(&ex_out.stderr).trim().to_string();
        let _ = std::fs::remove_dir_all(&stage_root);
        return Err(format!("Failed to extract update ZIP: {}", err));
    }

    if extract_dir.join("UAP.exe").is_file() {
        return Ok(extract_dir);
    }
    if let Ok(entries) = std::fs::read_dir(&extract_dir) {
        for ent in entries.flatten() {
            let p = ent.path();
            if p.is_dir() && p.join("UAP.exe").is_file() {
                return Ok(p);
            }
        }
    }
    let _ = std::fs::remove_dir_all(&stage_root);
    Err("Downloaded archive does not contain UAP.exe.".into())
}

/// Spawns a detached Windows updater script that waits for this process to exit,
/// replaces the running executable (and bundled `adb/` if present), cleans up temp files,
/// and relaunches the updated `UAP.exe`.
#[cfg(windows)]
pub fn launch_self_update_helper(staged_dir: &Path) -> Result<(), String> {
    let cur_exe = std::env::current_exe().map_err(|e| format!("Cannot locate current exe: {}", e))?;
    let cur_dir = cur_exe
        .parent()
        .ok_or_else(|| "Cannot locate current exe directory.".to_string())?;
    let new_exe = staged_dir.join("UAP.exe");
    if !new_exe.is_file() {
        return Err("Staged UAP.exe not found.".into());
    }
    let stage_root = staged_dir.parent().unwrap_or(staged_dir);
    let pid = std::process::id();
    let script_path = std::env::temp_dir().join(format!("uap_apply_update_{}.cmd", pid));

    let cur_exe_s = cur_exe.to_string_lossy();
    let cur_dir_s = cur_dir.to_string_lossy();
    let new_exe_s = new_exe.to_string_lossy();
    let staged_adb_s = staged_dir.join("adb").to_string_lossy().to_string();
    let target_adb_s = cur_dir.join("adb").to_string_lossy().to_string();
    let stage_root_s = stage_root.to_string_lossy();

    let cmd_body = format!(
        "@echo off\r\n\
        setlocal\r\n\
        set PID={pid}\r\n\
        for /L %%i in (1,1,40) do (\r\n\
          tasklist /FI \"PID eq %PID%\" 2>NUL | find \"%PID%\" >NUL\r\n\
          if errorlevel 1 goto :apply\r\n\
          ping -n 1 -w 250 127.0.0.1 >NUL\r\n\
        )\r\n\
        :apply\r\n\
        copy /Y \"{new_exe_s}\" \"{cur_exe_s}\" >NUL\r\n\
        if errorlevel 1 (\r\n\
          ping -n 2 127.0.0.1 >NUL\r\n\
          copy /Y \"{new_exe_s}\" \"{cur_exe_s}\" >NUL\r\n\
        )\r\n\
        if exist \"{staged_adb_s}\" (\r\n\
          if not exist \"{target_adb_s}\" mkdir \"{target_adb_s}\"\r\n\
          xcopy /E /I /Y \"{staged_adb_s}\\*\" \"{target_adb_s}\\\" >NUL 2>&1\r\n\
        )\r\n\
        start \"\" /D \"{cur_dir_s}\" \"{cur_exe_s}\"\r\n\
        rmdir /S /Q \"{stage_root_s}\" >NUL 2>&1\r\n\
        del \"%~f0\" >NUL 2>&1\r\n"
    );

    std::fs::write(&script_path, cmd_body).map_err(|e| format!("Failed to write updater script: {}", e))?;

    const DETACHED_PROCESS: u32 = 0x0000_0008;
    let mut cmd = Command::new("cmd.exe");
    cmd.creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS);
    cmd.args(["/C", &script_path.to_string_lossy()]);
    cmd.spawn().map_err(|e| format!("Failed to start updater helper: {}", e))?;
    Ok(())
}

#[cfg(not(windows))]
pub fn launch_self_update_helper(_staged_dir: &Path) -> Result<(), String> {
    Err("Self-update helper is only supported on Windows.".into())
}

pub fn parse_mdns_services(stdout: &str) -> Vec<(String, String, String)> {
    stdout
        .lines()
        .skip(1)
        .filter_map(|line| {
            let mut cols = line.split_whitespace();
            let inst = cols.next()?.to_string();
            let svc = cols.next()?.to_string();
            let addr = cols.next()?.to_string();
            Some((inst, svc, addr))
        })
        .collect()
}

pub fn parse_devices_output(stdout: &str) -> Vec<DeviceEntry> {
    let mut devices = Vec::new();
    for raw in stdout.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("List of devices") || line.starts_with("* ") {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 2 {
            continue;
        }
        let serial = parts[0].to_string();
        let state = parts[1].to_string();
        if !matches!(
            state.as_str(),
            "device" | "unauthorized" | "offline" | "recovery" | "sideload"
        ) {
            continue;
        }
        let mut model = String::new();
        let mut product = String::new();
        for tok in &parts[2..] {
            if let Some(m) = tok.strip_prefix("model:") {
                model = m.replace('_', " ");
            } else if let Some(p) = tok.strip_prefix("product:") {
                product = p.to_string();
            }
        }
        devices.push(DeviceEntry {
            serial,
            state,
            model,
            product,
        });
    }
    devices
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multiple_adb_devices() {
        let sample = "List of devices attached\nabc123 device product:onyx model:25053PC47G\n999 unauthorized usb:1-1\n";
        let devs = parse_devices_output(sample);
        assert_eq!(devs.len(), 2);
        assert_eq!(devs[0].serial, "abc123");
        assert_eq!(devs[0].model, "25053PC47G");
        assert_eq!(devs[1].state, "unauthorized");
    }

    #[test]
    fn parses_github_release_metadata_and_validates_asset_url() {
        let json = r#"{
            "tag_name": "v2.2.0",
            "html_url": "https://github.com/tkpch04/universal-android-profiler/releases/tag/v2.2.0",
            "assets": [
                {
                    "name": "UAP-v2.2.0-windows-x64.zip",
                    "browser_download_url": "https://github.com/tkpch04/universal-android-profiler/releases/download/v2.2.0/UAP-v2.2.0-windows-x64.zip"
                }
            ]
        }"#;
        let info = parse_github_release_json(json, "tkpch04/universal-android-profiler").unwrap();
        assert_eq!(info.tag, "v2.2.0");
        assert_eq!(
            info.zip_url.as_deref(),
            Some("https://github.com/tkpch04/universal-android-profiler/releases/download/v2.2.0/UAP-v2.2.0-windows-x64.zip")
        );

        // Untrusted third-party download URL must be rejected
        let evil = r#"{
            "tag_name": "v9.9.9",
            "assets": [{"name": "UAP-v9.9.9-windows-x64.zip", "browser_download_url": "https://evil.example/payload.zip"}]
        }"#;
        let info2 = parse_github_release_json(evil, "tkpch04/universal-android-profiler").unwrap();
        assert_eq!(info2.zip_url, None);

        // Rate-limit-free redirect + expanded_assets parser
        let repo = "tkpch04/universal-android-profiler";
        assert_eq!(
            parse_release_tag_from_url("https://github.com/tkpch04/universal-android-profiler/releases/tag/v2.2.1", repo).as_deref(),
            Some("v2.2.1")
        );
        let assets_html = r#"<a href="/tkpch04/universal-android-profiler/releases/download/v2.2.1/UAP-v2.2.1-windows-x64.zip">zip</a>"#;
        assert_eq!(
            parse_windows_zip_from_expanded_assets(assets_html, repo).as_deref(),
            Some("https://github.com/tkpch04/universal-android-profiler/releases/download/v2.2.1/UAP-v2.2.1-windows-x64.zip")
        );

        // mDNS services parser for Wireless Debugging QR pairing
        let mdns = "List of discovered mdns services\nstudio-uap1a2b3c\t_adb-tls-pairing._tcp\t192.168.1.5:37891\nadb-cbbcf157-xyz\t_adb-tls-connect._tcp\t192.168.1.5:35017\n";
        let svcs = parse_mdns_services(mdns);
        assert_eq!(svcs.len(), 2);
        assert_eq!(svcs[0], ("studio-uap1a2b3c".into(), "_adb-tls-pairing._tcp".into(), "192.168.1.5:37891".into()));
        assert_eq!(svcs[1].2, "192.168.1.5:35017");
    }
}
