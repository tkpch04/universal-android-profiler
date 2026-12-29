use crate::adb::DeviceInfo;
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct Tweak {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub description: &'static str,
    pub default_enabled: bool,
    pub experimental: bool,
    pub hyperos_only: bool,
    pub commands: &'static [&'static [&'static str]],
    pub revert_commands: &'static [&'static [&'static str]],
}

#[derive(Debug, Clone)]
pub struct Preset {
    pub name: &'static str,
    pub description: &'static str,
    pub tweaks: &'static [&'static str],
}

#[derive(Debug, Clone)]
pub struct MaintenanceTask {
    pub name: &'static str,
    pub description: &'static str,
    pub estimated_time: &'static str,
    pub commands: &'static [&'static [&'static str]],
}

pub const TWEAKS: &[Tweak] = &[
    Tweak {
        id: "refresh_lock",
        name: "Lock Peak Refresh Rate (Auto / Selected Hz)",
        category: "Display & UI",
        description: "Forces min, peak, and user refresh rate to your panel's max Hz (60/90/120/144Hz) to stop OEM throttling to 60Hz.",
        default_enabled: true,
        experimental: false,
        hyperos_only: false,
        commands: &[
            &["shell", "settings", "put", "system", "peak_refresh_rate", "120.0"],
            &["shell", "settings", "put", "system", "min_refresh_rate", "120.0"],
            &["shell", "settings", "put", "system", "user_refresh_rate", "120"],
        ],
        revert_commands: &[
            &["shell", "settings", "delete", "system", "min_refresh_rate"],
            &["shell", "settings", "delete", "system", "peak_refresh_rate"],
            &["shell", "settings", "put", "system", "user_refresh_rate", "120"],
        ],
    },
    Tweak {
        id: "anim_05x",
        name: "Snappy UI Animations (0.5x)",
        category: "Display & UI",
        description: "Halves window, transition, and animator durations for noticeably faster app switching across all Android devices.",
        default_enabled: true,
        experimental: false,
        hyperos_only: false,
        commands: &[
            &["shell", "settings", "put", "global", "window_animation_scale", "0.5"],
            &["shell", "settings", "put", "global", "transition_animation_scale", "0.5"],
            &["shell", "settings", "put", "global", "animator_duration_scale", "0.5"],
        ],
        revert_commands: &[
            &["shell", "settings", "put", "global", "window_animation_scale", "1.0"],
            &["shell", "settings", "put", "global", "transition_animation_scale", "1.0"],
            &["shell", "settings", "put", "global", "animator_duration_scale", "1.0"],
        ],
    },
    Tweak {
        id: "disable_blurs",
        name: "Disable Window Blurs & Reduce Transparency",
        category: "Display & UI",
        description: "Disables real-time Gaussian blur & transparency compositing to reduce GPU overhead and UI micro-stutters.",
        default_enabled: false,
        experimental: false,
        hyperos_only: false,
        commands: &[
            &["shell", "settings", "put", "global", "disable_window_blurs", "1"],
            &["shell", "settings", "put", "global", "accessibility_reduce_transparency", "1"],
        ],
        revert_commands: &[
            &["shell", "settings", "put", "global", "disable_window_blurs", "0"],
            &["shell", "settings", "put", "global", "accessibility_reduce_transparency", "0"],
        ],
    },
    Tweak {
        id: "disable_ram_ext",
        name: "Disable Virtual RAM (Memory Extension)",
        category: "Gaming & Performance",
        description: "Sets HyperOS Memory Extension (ram_expand_size) to 0 to avoid slow UFS swap stutters and reduce NAND wear.",
        default_enabled: true,
        experimental: false,
        hyperos_only: true,
        commands: &[&["shell", "settings", "put", "global", "ram_expand_size", "0"]],
        revert_commands: &[&["shell", "settings", "delete", "global", "ram_expand_size"]],
    },
    Tweak {
        id: "app_freezer",
        name: "Enable Cached Apps Freezer",
        category: "Gaming & Performance",
        description: "Freezes idle cached processes in RAM so they consume zero CPU cycles during gameplay or heavy multitasking.",
        default_enabled: true,
        experimental: false,
        hyperos_only: false,
        commands: &[&["shell", "settings", "put", "global", "cached_apps_freezer", "enabled"]],
        revert_commands: &[&["shell", "settings", "put", "global", "cached_apps_freezer", "default"]],
    },
    Tweak {
        id: "fixed_perf_mode",
        name: "Fixed Performance Mode",
        category: "Gaming & Performance",
        description: "Requests sustained CPU/GPU clock ceilings via Android PowerManager to cut frame-time jitter (resets on reboot).",
        default_enabled: false,
        experimental: false,
        hyperos_only: false,
        commands: &[&["shell", "cmd", "power", "set-fixed-performance-mode-enabled", "true"]],
        revert_commands: &[&["shell", "cmd", "power", "set-fixed-performance-mode-enabled", "false"]],
    },
    Tweak {
        id: "reduce_logging",
        name: "Disable Diagnostic & Security Telemetry Logs",
        category: "Privacy & Telemetry",
        description: "Stops background activity-start logging, security report uploads, and crash broadcasts.",
        default_enabled: true,
        experimental: false,
        hyperos_only: false,
        commands: &[
            &["shell", "settings", "put", "global", "activity_starts_logging_enabled", "0"],
            &["shell", "settings", "put", "global", "send_action_app_error", "0"],
            &["shell", "settings", "put", "system", "send_security_reports", "0"],
        ],
        revert_commands: &[
            &["shell", "settings", "put", "global", "activity_starts_logging_enabled", "1"],
            &["shell", "settings", "put", "global", "send_action_app_error", "1"],
            &["shell", "settings", "put", "system", "send_security_reports", "1"],
        ],
    },
    Tweak {
        id: "disable_msa",
        name: "Remove HyperOS System Ads (MSA)",
        category: "Privacy & Telemetry",
        description: "Removes com.miui.msa.global & com.miui.systemAdSolution for user 0 (fully reversible).",
        default_enabled: true,
        experimental: false,
        hyperos_only: true,
        commands: &[
            &["shell", "pm", "uninstall", "-k", "--user", "0", "com.miui.msa.global"],
            &["shell", "pm", "uninstall", "-k", "--user", "0", "com.miui.systemAdSolution"],
        ],
        revert_commands: &[
            &["shell", "cmd", "package", "install-existing", "com.miui.msa.global"],
            &["shell", "pm", "enable", "--user", "0", "com.miui.msa.global"],
        ],
    },
    Tweak {
        id: "disable_analytics",
        name: "Remove MIUI Analytics & Daemon",
        category: "Privacy & Telemetry",
        description: "Removes com.miui.analytics and com.miui.daemon background telemetry services for user 0.",
        default_enabled: true,
        experimental: false,
        hyperos_only: true,
        commands: &[
            &["shell", "pm", "uninstall", "-k", "--user", "0", "com.miui.analytics"],
            &["shell", "pm", "uninstall", "-k", "--user", "0", "com.miui.daemon"],
        ],
        revert_commands: &[
            &["shell", "cmd", "package", "install-existing", "com.miui.analytics"],
            &["shell", "pm", "enable", "--user", "0", "com.miui.analytics"],
            &["shell", "cmd", "package", "install-existing", "com.miui.daemon"],
            &["shell", "pm", "enable", "--user", "0", "com.miui.daemon"],
        ],
    },
    // ---- Experimental & Advanced ----
    Tweak {
        id: "exp_powerkeeper",
        name: "Reset PowerKeeper Thermal FPS Cap (Game Turbo Safe)",
        category: "Experimental & Advanced",
        description: "Clears com.miui.powerkeeper throttle cache via 'pm clear' without uninstalling it (safe for HyperOS 2/3 Game Turbo & refresh rate switching).",
        default_enabled: false,
        experimental: true,
        hyperos_only: true,
        commands: &[&["shell", "pm", "clear", "com.miui.powerkeeper"]],
        revert_commands: &[
            &["shell", "cmd", "package", "install-existing", "com.miui.powerkeeper"],
            &["shell", "pm", "enable", "--user", "0", "com.miui.powerkeeper"],
        ],
    },
    Tweak {
        id: "exp_joyose_clear",
        name: "Reset Joyose Thermal Cache (Temporary)",
        category: "Experimental & Advanced",
        description: "Clears com.xiaomi.joyose cloud thermal/FPS throttle cache via 'pm clear'. Safe for Game Turbo; automatically re-syncs later or after reboot.",
        default_enabled: false,
        experimental: true,
        hyperos_only: true,
        commands: &[&["shell", "pm", "clear", "com.xiaomi.joyose"]],
        revert_commands: &[&["shell", "pm", "enable", "--user", "0", "com.xiaomi.joyose"]],
    },
    Tweak {
        id: "exp_joyose_disable",
        name: "Suspend Joyose Thermal FPS Cap (Until Re-Enabled)",
        category: "Experimental & Advanced",
        description: "Removes com.xiaomi.joyose for user 0 (HyperOS 2/3 blocks pm disable-user) and restores it cleanly via 'install-existing' on Revert. USE A PHONE COOLER (<43C batt).",
        default_enabled: false,
        experimental: true,
        hyperos_only: true,
        commands: &[&["shell", "pm", "uninstall", "-k", "--user", "0", "com.xiaomi.joyose"]],
        revert_commands: &[
            &["shell", "cmd", "package", "install-existing", "com.xiaomi.joyose"],
            &["shell", "pm", "enable", "--user", "0", "com.xiaomi.joyose"],
        ],
    },
    Tweak {
        id: "exp_phantom_killer",
        name: "Disable Android Phantom Process Killer",
        category: "Experimental & Advanced",
        description: "Raises Android's 32-child-process ceiling so Unity/Termux/emulator background workers aren't silently killed.",
        default_enabled: false,
        experimental: true,
        hyperos_only: false,
        commands: &[
            &["shell", "device_config", "set_sync_disabled_for_tests", "persistent"],
            &["shell", "device_config", "put", "activity_manager", "max_phantom_processes", "2147483647"],
            &["shell", "settings", "put", "global", "settings_enable_monitor_phantom_procs", "false"],
        ],
        revert_commands: &[
            &["shell", "device_config", "set_sync_disabled_for_tests", "none"],
            &["shell", "device_config", "delete", "activity_manager", "max_phantom_processes"],
            &["shell", "settings", "put", "global", "settings_enable_monitor_phantom_procs", "true"],
        ],
    },
    Tweak {
        id: "exp_speed_driver",
        name: "HyperOS Speed Mode + Graphics Driver Override",
        category: "Experimental & Advanced",
        description: "Activates native HyperOS speed_mode=1 and forces updatable game graphics driver across apps.",
        default_enabled: false,
        experimental: true,
        hyperos_only: true,
        commands: &[
            &["shell", "settings", "put", "system", "speed_mode", "1"],
            &["shell", "settings", "put", "global", "updatable_driver_all_apps", "1"],
            &["shell", "settings", "put", "global", "game_driver_all_apps", "1"],
        ],
        revert_commands: &[
            &["shell", "settings", "put", "system", "speed_mode", "0"],
            &["shell", "settings", "put", "global", "updatable_driver_all_apps", "0"],
            &["shell", "settings", "put", "global", "game_driver_all_apps", "0"],
        ],
    },
    Tweak {
        id: "exp_network_latency",
        name: "Competitive Network & Radio Stabilization",
        category: "Experimental & Advanced",
        description: "Disables background Wi-Fi/BLE scanning and app standby throttling to minimize ping jitter in online matches.",
        default_enabled: false,
        experimental: true,
        hyperos_only: false,
        commands: &[
            &["shell", "settings", "put", "global", "wifi_scan_always_enabled", "0"],
            &["shell", "settings", "put", "global", "ble_scan_always_enabled", "0"],
            &["shell", "settings", "put", "global", "app_standby_enabled", "0"],
        ],
        revert_commands: &[
            &["shell", "settings", "put", "global", "wifi_scan_always_enabled", "1"],
            &["shell", "settings", "put", "global", "ble_scan_always_enabled", "1"],
            &["shell", "settings", "put", "global", "app_standby_enabled", "1"],
        ],
    },
    Tweak {
        id: "exp_touch_response",
        name: "Low-Latency Touch & Tap Thresholds",
        category: "Experimental & Advanced",
        description: "Reduces long-press/multi-press timeouts to 250ms and zeroes tap blocking thresholds for instant touch response.",
        default_enabled: false,
        experimental: true,
        hyperos_only: false,
        commands: &[
            &["shell", "settings", "put", "secure", "long_press_timeout", "250"],
            &["shell", "settings", "put", "secure", "multi_press_timeout", "250"],
            &["shell", "settings", "put", "secure", "tap_duration_threshold", "0.0"],
            &["shell", "settings", "put", "secure", "touch_blocking_period", "0.0"],
        ],
        revert_commands: &[
            &["shell", "settings", "put", "secure", "long_press_timeout", "400"],
            &["shell", "settings", "put", "secure", "multi_press_timeout", "300"],
            &["shell", "settings", "delete", "secure", "tap_duration_threshold"],
            &["shell", "settings", "delete", "secure", "touch_blocking_period"],
        ],
    },
];

pub fn build_tweak_commands(t: &Tweak, hz: u32, is_hyperos: bool) -> Vec<(String, Vec<String>)> {
    if t.hyperos_only && !is_hyperos {
        return Vec::new();
    }
    if t.id == "refresh_lock" {
        let hz_f = format!("{}.0", hz);
        let hz_i = hz.to_string();
        let mut out = vec![
            (
                format!("Lock {}Hz Refresh Rate", hz),
                vec!["shell".into(), "settings".into(), "put".into(), "system".into(), "peak_refresh_rate".into(), hz_f.clone()],
            ),
            (
                format!("Lock {}Hz Refresh Rate", hz),
                vec!["shell".into(), "settings".into(), "put".into(), "system".into(), "min_refresh_rate".into(), hz_f],
            ),
            (
                format!("Lock {}Hz Refresh Rate", hz),
                vec!["shell".into(), "settings".into(), "put".into(), "system".into(), "user_refresh_rate".into(), hz_i.clone()],
            ),
        ];
        if is_hyperos {
            out.push((
                format!("Lock {}Hz Refresh Rate", hz),
                vec!["shell".into(), "settings".into(), "put".into(), "system".into(), "miui_refresh_rate".into(), hz_i],
            ));
        }
        return out;
    }
    t.commands
        .iter()
        .map(|cmd| (t.name.to_string(), cmd.iter().map(|s| s.to_string()).collect()))
        .collect()
}

pub const PRESETS: &[Preset] = &[
    Preset {
        name: "Balanced Daily",
        description: "Snappy 0.5x UI, Peak Hz lock, Virtual RAM off, App Freezer, and ads/telemetry removed.",
        tweaks: &["refresh_lock", "anim_05x", "disable_ram_ext", "app_freezer", "reduce_logging", "disable_msa", "disable_analytics"],
    },
    Preset {
        name: "Max Gaming",
        description: "Peak Hz lock, blurs off, Virtual RAM off, App Freezer, Fixed Perf Mode, and ads/telemetry off.",
        tweaks: &[
            "refresh_lock",
            "anim_05x",
            "disable_blurs",
            "disable_ram_ext",
            "app_freezer",
            "fixed_perf_mode",
            "reduce_logging",
            "disable_msa",
            "disable_analytics",
        ],
    },
    Preset {
        name: "Mid-Range Boost",
        description: "Tuned for Redmi & mid-range HyperOS: kills blur/transparency lag, Virtual RAM off, 0.5x UI, ads off.",
        tweaks: &[
            "anim_05x",
            "disable_blurs",
            "disable_ram_ext",
            "app_freezer",
            "reduce_logging",
            "disable_msa",
            "disable_analytics",
        ],
    },
    Preset {
        name: "Battery Focus",
        description: "Keeps dynamic refresh rate, disables blurs & background logging, App Freezer on, ads/telemetry off.",
        tweaks: &[
            "anim_05x",
            "disable_blurs",
            "disable_ram_ext",
            "app_freezer",
            "reduce_logging",
            "disable_msa",
            "disable_analytics",
        ],
    },
];

pub const MAINTENANCE_TASKS: &[MaintenanceTask] = &[
    MaintenanceTask {
        name: "Manual UFS Storage fstrim",
        description: "Trims unused flash blocks on UFS storage to keep read/write speeds consistent.",
        estimated_time: "5-20 sec",
        commands: &[&["shell", "sm", "fstrim"]],
    },
    MaintenanceTask {
        name: "Trim App Caches",
        description: "Safely clears temporary app caches across all apps without touching logins or user data.",
        estimated_time: "5-15 sec",
        commands: &[&["shell", "pm", "trim-caches", "999999999999"]],
    },
    MaintenanceTask {
        name: "Post-OTA ART Speed-Profile Compile",
        description: "Compiles all installed apps with AOT speed-profile - fixes post-HyperOS-update stutter & heat.",
        estimated_time: "3-10 min",
        commands: &[&["shell", "cmd", "package", "compile", "-m", "speed-profile", "-a"]],
    },
    MaintenanceTask {
        name: "Background DEXopt Job",
        description: "Runs Android's built-in ART background optimization job for faster cold launches.",
        estimated_time: "1-5 min",
        commands: &[&["shell", "cmd", "package", "bg-dexopt-job"]],
    },
    MaintenanceTask {
        name: "Force Deep Doze Mode",
        description: "Immediately puts the device into deep idle/Doze state for standby testing.",
        estimated_time: "< 2 sec",
        commands: &[&["shell", "dumpsys", "deviceidle", "force-idle"]],
    },
    MaintenanceTask {
        name: "Exit Forced Doze Mode",
        description: "Restores normal Android Doze scheduling after testing.",
        estimated_time: "< 2 sec",
        commands: &[&["shell", "dumpsys", "deviceidle", "unforce"]],
    },
    MaintenanceTask {
        name: "Reset Battery Usage Stats",
        description: "Clears Android's battery history graph for fresh endurance tracking.",
        estimated_time: "< 2 sec",
        commands: &[&["shell", "dumpsys", "batterystats", "--reset"]],
    },
];

#[derive(Serialize)]
struct Snapshot<'a> {
    tool: String,
    author: &'static str,
    captured_at: String,
    device: &'a DeviceInfo,
    package_states: &'a HashMap<String, String>,
}

pub fn export_snapshot(
    info: &DeviceInfo,
    pkg_states: &HashMap<String, String>,
    dest: &Path,
) -> Result<(), String> {
    let snap = Snapshot {
        tool: format!("Universal Android Profiler (UAP) v{}", crate::config::APP_VERSION),
        author: "Timothy Kenneth",
        captured_at: chrono::Local::now().to_rfc3339(),
        device: info,
        package_states: pkg_states,
    };
    let json = serde_json::to_string_pretty(&snap).map_err(|e| e.to_string())?;
    std::fs::write(dest, json).map_err(|e| e.to_string())
}
