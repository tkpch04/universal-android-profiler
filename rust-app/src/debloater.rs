use crate::adb::{AdbClient, AdbResult};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub const PROTECTED_PACKAGES: &[&str] = &[
    "android",
    "com.android.systemui",
    "com.android.settings",
    "com.android.phone",
    "com.android.providers.settings",
    "com.android.vending",
    "com.google.android.gms",
    "com.google.android.gsf",
    "com.miui.home",
    "com.miui.securitycenter",
    "com.miui.rom",
    "com.miui.core",
    "com.miui.packageinstaller",
    "com.miui.global.packageinstaller",
    "com.xiaomi.finddevice",
    "com.miui.finddevice",
    "com.xiaomi.account",
    "com.xiaomi.xmsf",
    "com.xiaomi.joyose",
    "com.miui.powerkeeper",
    "com.lbe.security.miui",
];

#[derive(Debug, Clone)]
pub struct BloatPackage {
    pub package: &'static str,
    pub label: &'static str,
    pub risk: &'static str, // "Safe" | "Optional"
    pub description: &'static str,
}

pub const CURATED_BLOAT: &[BloatPackage] = &[
    BloatPackage { package: "com.miui.msa.global", label: "MSA (HyperOS System Ads)", risk: "Safe", description: "System ad injection service on Global HyperOS." },
    BloatPackage { package: "com.miui.systemAdSolution", label: "System Ad Solution (CN)", risk: "Safe", description: "System ad service on China ROM builds." },
    BloatPackage { package: "com.miui.analytics", label: "MIUI Analytics", risk: "Safe", description: "Background Xiaomi usage telemetry collector." },
    BloatPackage { package: "com.miui.daemon", label: "MIUI Daemon", risk: "Safe", description: "Background diagnostic & telemetry daemon." },
    BloatPackage { package: "com.miui.miservice", label: "Services & Feedback", risk: "Safe", description: "Xiaomi feedback and support reporter." },
    BloatPackage { package: "com.miui.bugreport", label: "Bug Report", risk: "Safe", description: "HyperOS bug report uploader." },
    BloatPackage { package: "com.miui.yellowpage", label: "Yellow Pages", risk: "Safe", description: "Caller ID / Yellow Pages spam directory." },
    BloatPackage { package: "com.miui.hybrid", label: "Quick Apps Service", risk: "Safe", description: "Instant web-app framework used by Xiaomi ads." },
    BloatPackage { package: "com.miui.hybrid.accessory", label: "Quick Apps Accessory", risk: "Safe", description: "Companion service for Quick Apps." },
    BloatPackage { package: "com.xiaomi.mipicks", label: "GetApps Store", risk: "Safe", description: "Xiaomi secondary app store (Play Store unaffected)." },
    BloatPackage { package: "com.xiaomi.glgm", label: "Xiaomi Games", risk: "Safe", description: "Preloaded Xiaomi Game Center / ad hub." },
    BloatPackage { package: "com.xiaomi.barrage", label: "Xiaomi Barrage", risk: "Safe", description: "Floating game notification marquee overlay." },
    BloatPackage { package: "com.xiaomi.payment", label: "Mi Pay / Coin", risk: "Safe", description: "Xiaomi regional payment/coin stub." },
    BloatPackage { package: "com.mi.globalminusscreen", label: "App Vault (-1 Screen)", risk: "Safe", description: "Leftmost launcher widget shelf (safe if unused)." },
    BloatPackage { package: "com.facebook.appmanager", label: "Meta App Manager", risk: "Safe", description: "Background Meta auto-updater stub." },
    BloatPackage { package: "com.facebook.services", label: "Meta Services", risk: "Safe", description: "Background Meta notification/update service." },
    BloatPackage { package: "com.facebook.system", label: "Meta App Installer", risk: "Safe", description: "Background Meta silent installer stub." },
    BloatPackage { package: "com.amazon.appmanager", label: "Amazon App Manager", risk: "Safe", description: "Preloaded Amazon partner stub." },
    BloatPackage { package: "com.microsoft.appmanager", label: "Microsoft App Manager", risk: "Safe", description: "Preloaded Microsoft partner stub." },
    BloatPackage { package: "com.google.android.feedback", label: "Google Feedback", risk: "Safe", description: "Google crash/feedback submission agent." },
    BloatPackage { package: "com.mi.globalbrowser", label: "Mi Browser", risk: "Optional", description: "Xiaomi stock browser (safe if using Chrome/Brave)." },
    BloatPackage { package: "com.miui.player", label: "Mi Music", risk: "Optional", description: "Xiaomi stock music player." },
    BloatPackage { package: "com.miui.videoplayer", label: "Mi Video", risk: "Optional", description: "Xiaomi stock video player." },
    BloatPackage { package: "com.miui.compass", label: "Mi Compass", risk: "Optional", description: "Stock compass utility." },
    BloatPackage { package: "com.miui.notes", label: "Mi Notes", risk: "Optional", description: "Stock notes app." },
    BloatPackage { package: "com.miui.weather2", label: "Mi Weather", risk: "Optional", description: "Stock weather app and widget." },
    BloatPackage { package: "com.google.android.apps.wellbeing", label: "Digital Wellbeing", risk: "Optional", description: "Screen-time tracker." },
    BloatPackage { package: "com.google.android.marvin.talkback", label: "Android Accessibility Suite", risk: "Optional", description: "TalkBack screen reader." },
];

#[derive(Serialize, Deserialize)]
pub struct DebloatProfile {
    pub tool: String,
    pub saved_at: String,
    pub device: String,
    pub packages: Vec<String>,
}

pub fn export_debloat_profile(device: &str, pkgs: &[String], dest: &Path) -> Result<(), String> {
    let prof = DebloatProfile {
        tool: format!("Universal Android Profiler (UAP) v{}", crate::config::APP_VERSION),
        saved_at: chrono::Local::now().to_rfc3339(),
        device: device.into(),
        packages: pkgs.to_vec(),
    };
    let json = serde_json::to_string_pretty(&prof).map_err(|e| e.to_string())?;
    std::fs::write(dest, json).map_err(|e| e.to_string())
}

pub fn import_debloat_profile(src: &Path) -> Result<Vec<String>, String> {
    let raw = std::fs::read_to_string(src).map_err(|e| e.to_string())?;
    let prof: DebloatProfile = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    Ok(prof
        .packages
        .into_iter()
        .filter(|p| !is_protected(p))
        .collect())
}

pub fn is_protected(pkg: &str) -> bool {
    PROTECTED_PACKAGES.contains(&pkg.trim())
}

fn parse_pkg_list(stdout: &str) -> HashSet<String> {
    stdout
        .lines()
        .filter_map(|l| l.trim().strip_prefix("package:").map(|s| s.trim().to_string()))
        .collect()
}

pub fn scan_packages(adb: &AdbClient) -> HashMap<String, String> {
    let active_res = adb.shell(&["pm", "list", "packages"]);
    if !active_res.ok {
        return HashMap::new();
    }
    let active = parse_pkg_list(&active_res.stdout);
    let dis_res = adb.shell(&["pm", "list", "packages", "-d"]);
    let disabled = if dis_res.ok {
        parse_pkg_list(&dis_res.stdout)
    } else {
        HashSet::new()
    };
    let all_res = adb.shell(&["pm", "list", "packages", "-u"]);
    let all_u = if all_res.ok {
        parse_pkg_list(&all_res.stdout)
    } else {
        active.clone()
    };

    let mut map = HashMap::new();
    for item in CURATED_BLOAT {
        let st = if disabled.contains(item.package) {
            "Disabled"
        } else if active.contains(item.package) {
            "Installed"
        } else if all_u.contains(item.package) {
            "Removed"
        } else {
            "Not Present"
        };
        map.insert(item.package.to_string(), st.to_string());
    }
    map
}

pub fn disable_package(adb: &AdbClient, pkg: &str) -> AdbResult {
    if is_protected(pkg) {
        return AdbResult {
            ok: false,
            returncode: -1,
            stdout: String::new(),
            stderr: format!("Blocked: {} is a protected system package.", pkg),
        };
    }
    let res = adb.shell(&["pm", "disable-user", "--user", "0", pkg]);
    if !res.ok
        && (res.combined().contains("Cannot disable system packages")
            || res.combined().contains("SecurityException"))
    {
        let fb = adb.shell(&["pm", "uninstall", "-k", "--user", "0", pkg]);
        if fb.ok {
            return AdbResult {
                ok: true,
                returncode: fb.returncode,
                stdout: format!("{} (auto-fallback: uninstall --user 0)", fb.stdout),
                stderr: fb.stderr,
            };
        }
        return fb;
    }
    res
}

pub fn uninstall_package(adb: &AdbClient, pkg: &str) -> AdbResult {
    if is_protected(pkg) {
        return AdbResult {
            ok: false,
            returncode: -1,
            stdout: String::new(),
            stderr: format!("Blocked: {} is a protected system package.", pkg),
        };
    }
    adb.shell(&["pm", "uninstall", "-k", "--user", "0", pkg])
}

pub fn restore_package(adb: &AdbClient, pkg: &str) -> AdbResult {
    let r1 = adb.shell(&["cmd", "package", "install-existing", pkg]);
    let r2 = adb.shell(&["pm", "enable", "--user", "0", pkg]);
    let ok = r1.ok || r2.ok;
    AdbResult {
        ok,
        returncode: if ok { 0 } else { r1.returncode },
        stdout: format!("{} {}", r1.stdout, r2.stdout).trim().to_string(),
        stderr: format!("{} {}", r1.stderr, r2.stderr).trim().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joyose_and_core_are_protected() {
        assert!(is_protected("com.xiaomi.joyose"));
        assert!(is_protected("com.xiaomi.finddevice"));
        assert!(is_protected("com.xiaomi.xmsf"));
        assert!(!CURATED_BLOAT.iter().any(|b| b.package == "com.xiaomi.joyose"));
    }
}
