#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod adb;
mod config;
mod debloater;
mod telemetry;
mod theme;
mod tweaks;

use adb::{
    check_github_latest_release, download_and_stage_update, launch_self_update_helper, AdbClient,
    DeviceEntry, DeviceInfo, ReleaseInfo,
};
use config::{AppConfig, APP_AUTHOR, APP_NAME, APP_SHORT, APP_VERSION, GITHUB_REPO, GITHUB_URL};
use debloater::{
    disable_package, export_debloat_profile, import_debloat_profile, restore_package, scan_packages,
    uninstall_package, CURATED_BLOAT,
};
use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};
use egui_plot::{HLine, Line, LineStyle, Plot, PlotPoints, Points};
use std::collections::{BTreeMap, HashMap};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc::{self, Receiver, Sender},
    Arc,
};
use std::time::{Duration, Instant};
use telemetry::{
    compute_summary, export_csv, export_html_report, thermal_status_name, ChargingState, PerfSample,
    SensorSource, SessionSummary, TelemetryMonitor,
};
use theme::{
    apply_visuals, apply_windows_titlebar, sanitize_setting, semantic_load_bar, semantic_temp_bar,
    semantic_temp_text, Palette, DANGER, POCO_YELLOW, SUCCESS, WARNING,
};
use tweaks::{build_tweak_commands, export_snapshot, MAINTENANCE_TASKS, PRESETS, TWEAKS};

const WINDOW_TITLE: &str = "Universal Android Profiler (UAP)";

#[derive(Clone, Copy, PartialEq, Eq)]
enum NavTab {
    Dashboard,
    Monitor,
    Sensors,
    Tweaks,
    Debloater,
    Toolbox,
    Settings,
    Log,
    About,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SensorViewMode {
    Grid,
    Graphs,
    ThermalMap,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SensorMetricMode {
    Live,
    Avg,
    Peak,
    All,
}

#[derive(Debug, Clone, Copy, Default)]
struct MetricAgg {
    cur: f32,
    min: f32,
    max: f32,
    sum: f64,
    count: u64,
}

impl MetricAgg {
    fn push(&mut self, v: f32) {
        self.cur = v;
        if self.count == 0 {
            self.min = v;
            self.max = v;
        } else {
            self.min = self.min.min(v);
            self.max = self.max.max(v);
        }
        self.sum += v as f64;
        self.count += 1;
    }

    fn avg(&self) -> f32 {
        if self.count == 0 { 0.0 } else { (self.sum / self.count as f64) as f32 }
    }

    fn pick(&self, mode: SensorMetricMode) -> f32 {
        match mode {
            SensorMetricMode::Live | SensorMetricMode::All => self.cur,
            SensorMetricMode::Avg => self.avg(),
            SensorMetricMode::Peak => self.max,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct CoreAgg {
    load: MetricAgg,
    mhz: MetricAgg,
    temp: MetricAgg,
}

enum BgMsg {
    Log(String),
    Status(String),
    Progress(f32),
    Busy(bool),
    DevicesUpdated {
        devices: Vec<DeviceEntry>,
        active_serial: Option<String>,
        info: DeviceInfo,
        error: Option<String>,
    },
    PackageStates(HashMap<String, String>),
    PerfTick(PerfSample),
    WifiIpDetected(String),
    ShellOutput(String),
    UpdateCheckResult(Result<ReleaseInfo, String>),
    UpdateStageResult(Result<std::path::PathBuf, String>),
}

enum ConfirmAction {
    RevertAll,
    ApplyPreset(String),
    Debloat(String, Vec<String>),
    Reboot(String),
    ExitDevMode,
}

struct UapApp {
    cfg: AppConfig,
    tab: NavTab,
    adb: AdbClient,
    devices: Vec<DeviceEntry>,
    conn_filter: String,
    device_info: DeviceInfo,
    conn_error: Option<String>,
    busy: bool,
    status_text: String,
    progress: f32,
    logs: Vec<String>,

    // Welcome / Onboarding & Native Chrome
    welcome_open: bool,
    welcome_dont_show: bool,
    titlebar_applied: bool,
    active_preset: Option<String>,

    // Tweaks, Debloater & Toolbox state
    tweak_checked: HashMap<String, bool>,
    bloat_checked: HashMap<String, bool>,
    package_states: HashMap<String, String>,
    bloat_search: String,
    bloat_risk_filter: String,
    wifi_ip: String,
    game_pkg: String,
    game_mode: String,
    game_downscale: String,
    game_fps: String,
    notif_pkg: String,
    quick_shell_cmd: String,
    quick_shell_out: String,

    // Live Telemetry & Baseline Compare
    sensor_view: SensorViewMode,
    sensor_metric: SensorMetricMode,
    perf_running: Arc<AtomicBool>,
    poll_interval_atomic: Arc<AtomicU64>,
    watcher_stop: Arc<AtomicBool>,
    perf_override_pkg: String,
    perf_samples: Vec<PerfSample>,
    perf_summary: SessionSummary,
    baseline_summary: Option<SessionSummary>,
    core_agg: [CoreAgg; 8],
    cpu_cluster_agg: BTreeMap<String, MetricAgg>,
    gpu_agg: BTreeMap<String, MetricAgg>,
    npu_agg: BTreeMap<String, MetricAgg>,
    extra_agg: BTreeMap<String, MetricAgg>,
    sensor_agg: HashMap<String, MetricAgg>,

    // Update checker & 1-click self-updater state
    update_checking: bool,
    update_installing: bool,
    update_available: Option<ReleaseInfo>,
    update_status: Option<(bool, String)>,
    pending_self_update_exit: bool,

    // Confirm modal
    confirm_modal: Option<(String, String, ConfirmAction)>,

    tx: Sender<BgMsg>,
    rx: Receiver<BgMsg>,
}

impl UapApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let cfg = AppConfig::load();
        Self::setup_fonts(&cc.egui_ctx);
        Self::apply_style(&cc.egui_ctx, &cfg);

        let (tx, rx) = mpsc::channel();
        let custom = if cfg.custom_adb_path.trim().is_empty() {
            None
        } else {
            Some(cfg.custom_adb_path.as_str())
        };
        let adb = AdbClient::new(custom);

        let mut tweak_checked = HashMap::new();
        for t in TWEAKS {
            tweak_checked.insert(t.id.to_string(), t.default_enabled);
        }
        let mut bloat_checked = HashMap::new();
        for b in CURATED_BLOAT {
            bloat_checked.insert(b.package.to_string(), false);
        }

        let welcome_open = cfg.show_welcome;
        let app = Self {
            cfg: cfg.clone(),
            tab: NavTab::Dashboard,
            adb,
            devices: Vec::new(),
            conn_filter: "All".into(),
            device_info: DeviceInfo::default(),
            conn_error: None,
            busy: false,
            status_text: "Ready".into(),
            progress: 0.0,
            logs: Vec::new(),
            welcome_open,
            welcome_dont_show: !welcome_open,
            titlebar_applied: false,
            active_preset: None,
            tweak_checked,
            bloat_checked,
            package_states: HashMap::new(),
            bloat_search: String::new(),
            bloat_risk_filter: "All".into(),
            wifi_ip: String::new(),
            game_pkg: "com.mobile.legends".into(),
            game_mode: "performance".into(),
            game_downscale: "1.0".into(),
            game_fps: "120".into(),
            notif_pkg: "com.whatsapp".into(),
            quick_shell_cmd: String::new(),
            quick_shell_out: String::new(),
            sensor_view: SensorViewMode::Grid,
            sensor_metric: SensorMetricMode::All,
            perf_running: Arc::new(AtomicBool::new(false)),
            poll_interval_atomic: Arc::new(AtomicU64::new(cfg.poll_interval_ms.clamp(200, 5000))),
            watcher_stop: Arc::new(AtomicBool::new(false)),
            perf_override_pkg: String::new(),
            perf_samples: Vec::new(),
            perf_summary: SessionSummary::default(),
            baseline_summary: None,
            core_agg: [CoreAgg::default(); 8],
            cpu_cluster_agg: BTreeMap::new(),
            gpu_agg: BTreeMap::new(),
            npu_agg: BTreeMap::new(),
            extra_agg: BTreeMap::new(),
            sensor_agg: HashMap::new(),
            update_checking: false,
            update_installing: false,
            update_available: None,
            update_status: None,
            pending_self_update_exit: false,
            confirm_modal: None,
            tx,
            rx,
        };
        app.start_adb_watcher();
        app
    }

    fn start_adb_watcher(&self) {
        let tx = self.tx.clone();
        let stop = self.watcher_stop.clone();
        let mut adb = self.adb.clone();
        std::thread::spawn(move || {
            let mut last_sig = String::from("__INIT__");
            while !stop.load(Ordering::Relaxed) {
                if adb.adb_path.is_some() {
                    if let Ok(devs) = adb.list_devices() {
                        let sig: String = devs
                            .iter()
                            .map(|d| format!("{}:{}", d.serial, d.state))
                            .collect::<Vec<_>>()
                            .join("|");
                        if sig != last_sig {
                            last_sig = sig;
                            let ready: Vec<&DeviceEntry> = devs.iter().filter(|d| d.state == "device").collect();
                            if !ready.is_empty() {
                                let keep = adb
                                    .serial
                                    .as_ref()
                                    .filter(|s| ready.iter().any(|d| &d.serial == *s))
                                    .cloned();
                                let active = keep.unwrap_or_else(|| ready[0].serial.clone());
                                adb.serial = Some(active.clone());
                                let info = adb.get_device_info();
                                let model = info.model.clone();
                                let _ = tx.send(BgMsg::Log(format!("[Auto-ADB] Connected: {} ({})", model, active)));
                                let _ = tx.send(BgMsg::DevicesUpdated {
                                    devices: devs,
                                    active_serial: Some(active.clone()),
                                    info,
                                    error: None,
                                });
                                let _ = tx.send(BgMsg::Progress(1.0));
                                let _ = tx.send(BgMsg::Status(format!("Connected: {} ({})", model, active)));
                            } else {
                                let unauth = devs.iter().any(|d| d.state == "unauthorized");
                                let msg = if unauth {
                                    "Device unauthorized - tap 'Allow USB debugging' on your phone."
                                } else {
                                    "Listening for ADB devices... Plug in any Android device via USB or connect Wireless ADB."
                                };
                                adb.serial = None;
                                let _ = tx.send(BgMsg::DevicesUpdated {
                                    devices: devs,
                                    active_serial: None,
                                    info: DeviceInfo::default(),
                                    error: Some(msg.into()),
                                });
                                let _ = tx.send(BgMsg::Progress(0.0));
                                let _ = tx.send(BgMsg::Status("Listening for ADB devices...".into()));
                            }
                        }
                    }
                }
                for _ in 0..20 {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        });
    }

    fn setup_fonts(ctx: &egui::Context) {
        let mut fonts = egui::FontDefinitions::default();
        if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
            fonts.font_data.insert(
                "segoe_ui".to_owned(),
                std::sync::Arc::new(egui::FontData::from_owned(bytes)),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "segoe_ui".to_owned());
        }
        if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\consola.ttf") {
            fonts.font_data.insert(
                "consolas".to_owned(),
                std::sync::Arc::new(egui::FontData::from_owned(bytes)),
            );
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .insert(0, "consolas".to_owned());
        }
        ctx.set_fonts(fonts);
    }

    fn apply_style(ctx: &egui::Context, cfg: &AppConfig) {
        apply_visuals(ctx, cfg);
        let _ = apply_windows_titlebar(WINDOW_TITLE, cfg.dark_mode);
    }

    fn pal(&self) -> Palette {
        Palette::for_mode(self.cfg.dark_mode)
    }

    fn accent(&self) -> Color32 {
        POCO_YELLOW
    }

    fn effective_target_hz(&self) -> u32 {
        if self.cfg.target_refresh_hz > 0 {
            self.cfg.target_refresh_hz
        } else if self.device_info.max_refresh_hz >= 60 {
            self.device_info.max_refresh_hz
        } else {
            120
        }
    }

    fn push_log(&mut self, msg: impl Into<String>) {
        let ts = chrono::Local::now().format("%H:%M:%S");
        self.logs.push(format!("[{}] {}", ts, msg.into()));
        if self.logs.len() > 1500 {
            self.logs.drain(0..500);
        }
    }

    fn drain_bg(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                BgMsg::Log(s) => self.push_log(s),
                BgMsg::Status(s) => self.status_text = s,
                BgMsg::Progress(p) => self.progress = p.clamp(0.0, 1.0),
                BgMsg::Busy(b) => self.busy = b,
                BgMsg::DevicesUpdated {
                    devices,
                    active_serial,
                    info,
                    error,
                } => {
                    self.devices = devices;
                    self.adb.serial = active_serial;
                    self.device_info = info;
                    self.conn_error = error;
                }
                BgMsg::PackageStates(map) => self.package_states = map,
                BgMsg::WifiIpDetected(ip) => self.wifi_ip = ip,
                BgMsg::ShellOutput(out) => self.quick_shell_out = out,
                BgMsg::UpdateCheckResult(res) => {
                    self.update_checking = false;
                    match res {
                        Ok(rel) => {
                            let parse_sv = |s: &str| -> (u32, u32, u32) {
                                let mut it = s.trim().trim_start_matches(['v', 'V']).split('.');
                                let maj = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
                                let min = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
                                let pat = it
                                    .next()
                                    .and_then(|x| x.split('-').next())
                                    .and_then(|x| x.parse().ok())
                                    .unwrap_or(0);
                                (maj, min, pat)
                            };
                            let remote = parse_sv(&rel.tag);
                            let local = parse_sv(APP_VERSION);
                            if remote > local {
                                self.update_status = Some((
                                    false,
                                    format!("New release available: {} (current v{}).", rel.tag, APP_VERSION),
                                ));
                                self.update_available = Some(rel);
                            } else if remote == local {
                                self.update_available = None;
                                self.update_status = Some((true, format!("You are up to date (v{}).", APP_VERSION)));
                            } else {
                                self.update_available = None;
                                self.update_status = Some((
                                    true,
                                    format!("You are on a newer build (v{}, latest release: {}).", APP_VERSION, rel.tag),
                                ));
                            }
                        }
                        Err(e) => {
                            self.update_available = None;
                            self.update_status = Some((false, e));
                        }
                    }
                }
                BgMsg::UpdateStageResult(res) => {
                    self.update_installing = false;
                    match res {
                        Ok(staged_dir) => {
                            self.stop_perf_monitor();
                            self.watcher_stop.store(true, Ordering::Relaxed);
                            let _ = self.cfg.save();
                            match launch_self_update_helper(&staged_dir) {
                                Ok(()) => {
                                    self.push_log("[Update] Update staged. Restarting UAP to apply update...");
                                    self.status_text = "Applying update and restarting UAP...".into();
                                    self.update_status = Some((true, "Applying update and restarting UAP...".into()));
                                    self.pending_self_update_exit = true;
                                }
                                Err(e) => {
                                    self.push_log(format!("[ERROR] Self-update launch failed: {}", e));
                                    self.update_status = Some((false, e));
                                    self.status_text = "Update failed.".into();
                                }
                            }
                        }
                        Err(e) => {
                            self.push_log(format!("[ERROR] Update download failed: {}", e));
                            self.update_status = Some((false, e));
                            self.status_text = "Update download failed.".into();
                            self.progress = 0.0;
                        }
                    }
                }
                BgMsg::PerfTick(sample) => {
                    for c in &sample.cores {
                        if c.core_id < 8 {
                            self.core_agg[c.core_id].load.push(c.load_pct);
                            if c.cur_mhz > 0 {
                                self.core_agg[c.core_id].mhz.push(c.cur_mhz as f32);
                            }
                            if let Some(t) = c.temp_c {
                                self.core_agg[c.core_id].temp.push(t);
                            }
                        }
                    }
                    for (k, &v) in &sample.cpu_cluster_temps {
                        self.cpu_cluster_agg.entry(k.clone()).or_default().push(v);
                    }
                    for (k, &v) in &sample.gpu_temps {
                        self.gpu_agg.entry(k.clone()).or_default().push(v);
                    }
                    for (k, &v) in &sample.npu_temps {
                        self.npu_agg.entry(k.clone()).or_default().push(v);
                    }
                    for (k, &v) in &sample.extra_temps {
                        self.extra_agg.entry(k.clone()).or_default().push(v);
                    }
                    for (k, v) in [
                        ("power_w", sample.power_w),
                        ("current_ma", sample.current_ma),
                        ("voltage_v", sample.voltage_v),
                        ("skin_temp", sample.skin_temp_c),
                        ("batt_temp", sample.battery_temp_c),
                        ("cpu_peak", sample.cpu_temp_c),
                        ("gpu_peak", sample.gpu_temp_c),
                    ] {
                        if let Some(val) = v {
                            self.sensor_agg.entry(k.into()).or_default().push(val);
                        }
                    }
                    self.perf_samples.push(sample);
                    self.perf_summary = compute_summary(&self.perf_samples);
                }
            }
        }
    }

    fn refresh_devices(&mut self) {
        if self.busy {
            return;
        }
        let tx = self.tx.clone();
        let mut adb = self.adb.clone();
        std::thread::spawn(move || {
            let _ = tx.send(BgMsg::Busy(true));
            let _ = tx.send(BgMsg::Status("Scanning ADB devices...".into()));
            let _ = tx.send(BgMsg::Progress(0.25));
            match adb.list_devices() {
                Err(e) => {
                    let _ = tx.send(BgMsg::Log(format!("[ERROR] {}", e)));
                    let _ = tx.send(BgMsg::DevicesUpdated {
                        devices: vec![],
                        active_serial: None,
                        info: DeviceInfo::default(),
                        error: Some(e),
                    });
                    let _ = tx.send(BgMsg::Progress(0.0));
                    let _ = tx.send(BgMsg::Status("ADB error".into()));
                }
                Ok(devs) => {
                    let ready: Vec<&DeviceEntry> = devs.iter().filter(|d| d.state == "device").collect();
                    if !ready.is_empty() {
                        let keep = adb
                            .serial
                            .as_ref()
                            .filter(|s| ready.iter().any(|d| &d.serial == *s))
                            .cloned();
                        let active = keep.unwrap_or_else(|| ready[0].serial.clone());
                        adb.serial = Some(active.clone());
                        let _ = tx.send(BgMsg::Log(format!("[OK] Active device: {}", active)));
                        let _ = tx.send(BgMsg::Progress(0.65));
                        let info = adb.get_device_info();
                        let model = info.model.clone();
                        let _ = tx.send(BgMsg::DevicesUpdated {
                            devices: devs,
                            active_serial: Some(active.clone()),
                            info,
                            error: None,
                        });
                        let _ = tx.send(BgMsg::Progress(1.0));
                        let _ = tx.send(BgMsg::Status(format!("Connected: {} ({})", model, active)));
                    } else {
                        let unauth = devs.iter().any(|d| d.state == "unauthorized");
                        let msg = if unauth {
                            "Device unauthorized - tap 'Allow USB debugging' on your phone."
                        } else {
                            "No authorized device found. Connect any Android device via USB or Wireless ADB."
                        };
                        let _ = tx.send(BgMsg::Log(format!("[WARN] {}", msg)));
                        let _ = tx.send(BgMsg::DevicesUpdated {
                            devices: devs,
                            active_serial: None,
                            info: DeviceInfo::default(),
                            error: Some(msg.into()),
                        });
                        let _ = tx.send(BgMsg::Progress(0.0));
                        let _ = tx.send(BgMsg::Status("Not connected".into()));
                    }
                }
            }
            let _ = tx.send(BgMsg::Busy(false));
        });
    }

    fn run_batch(&mut self, steps: Vec<(String, Vec<String>)>, label: String, refresh_after: bool) {
        if self.busy || self.adb.serial.is_none() {
            return;
        }
        let tx = self.tx.clone();
        let adb = self.adb.clone();
        let devs = self.devices.clone();
        std::thread::spawn(move || {
            let _ = tx.send(BgMsg::Busy(true));
            let _ = tx.send(BgMsg::Progress(0.0));
            let total = steps.len().max(1);
            let _ = tx.send(BgMsg::Log(format!("--- Starting: {} ({} command(s)) ---", label, total)));
            let mut ok_cnt = 0;
            let mut fail_cnt = 0;

            for (i, (desc, args)) in steps.into_iter().enumerate() {
                let _ = tx.send(BgMsg::Status(format!("[{}/{}] {}", i + 1, total, desc)));
                let _ = tx.send(BgMsg::Log(format!("[{}/{}] {}: adb {}", i + 1, total, desc, args.join(" "))));
                let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
                let res = adb.run(&refs, true);
                let combined = res.combined();
                let already_removed = !res.ok
                    && args.iter().any(|a| a == "uninstall")
                    && combined.to_lowercase().contains("not installed for 0");
                if res.ok || already_removed {
                    ok_cnt += 1;
                    let extra = if already_removed {
                        " (Already removed)".to_string()
                    } else if res.stdout.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", res.stdout)
                    };
                    let _ = tx.send(BgMsg::Log(format!("    -> OK{}", extra)));
                } else {
                    fail_cnt += 1;
                    let _ = tx.send(BgMsg::Log(format!("    -> FAILED ({}): {}", res.returncode, combined)));
                }
                let _ = tx.send(BgMsg::Progress((i + 1) as f32 / total as f32));
            }
            let _ = tx.send(BgMsg::Log(format!("--- Finished: {} ({} OK, {} failed) ---", label, ok_cnt, fail_cnt)));
            if refresh_after {
                let info = adb.get_device_info();
                let _ = tx.send(BgMsg::DevicesUpdated {
                    devices: devs,
                    active_serial: adb.serial.clone(),
                    info,
                    error: None,
                });
            }
            let _ = tx.send(BgMsg::Status(format!("{}: {} OK, {} failed", label, ok_cnt, fail_cnt)));
            let _ = tx.send(BgMsg::Busy(false));
        });
    }

    fn auto_connect_wireless(&mut self) {
        if self.busy || self.adb.serial.is_none() {
            return;
        }
        let tx = self.tx.clone();
        let adb = self.adb.clone();
        std::thread::spawn(move || {
            let _ = tx.send(BgMsg::Busy(true));
            let _ = tx.send(BgMsg::Status("Detecting phone Wi-Fi IP & enabling Wireless ADB...".into()));
            let _ = tx.send(BgMsg::Progress(0.25));

            let Some(ip) = adb.detect_wifi_ip() else {
                let _ = tx.send(BgMsg::Log("[FAIL] Wireless ADB: Could not read Wi-Fi IP from phone. Make sure phone is on Wi-Fi.".into()));
                let _ = tx.send(BgMsg::Status("Phone Wi-Fi IP not found.".into()));
                let _ = tx.send(BgMsg::Progress(0.0));
                let _ = tx.send(BgMsg::Busy(false));
                return;
            };
            let target = if ip.matches(':').count() > 1 {
                format!("[{}]:5555", ip)
            } else {
                format!("{}:5555", ip)
            };
            let _ = tx.send(BgMsg::WifiIpDetected(target.clone()));
            let _ = tx.send(BgMsg::Log(format!("[OK] Detected phone Wi-Fi IP: {}", target)));
            let _ = tx.send(BgMsg::Progress(0.55));

            let t_res = adb.enable_tcpip(5555);
            let _ = tx.send(BgMsg::Log(format!("[TCP/IP 5555] {}", t_res.combined())));
            std::thread::sleep(Duration::from_millis(1200));

            let _ = tx.send(BgMsg::Progress(0.85));
            let c_res = adb.connect_wireless(&target);
            let _ = tx.send(BgMsg::Log(format!("[Wireless ADB] {}", c_res.combined())));
            if c_res.ok || c_res.stdout.to_lowercase().contains("connected to") {
                if let Ok(devs) = adb.list_devices() {
                    let mut adb_w = adb.clone();
                    adb_w.serial = Some(target.clone());
                    let info = adb_w.get_device_info();
                    let _ = tx.send(BgMsg::DevicesUpdated {
                        devices: devs,
                        active_serial: Some(target.clone()),
                        info,
                        error: None,
                    });
                }
                let _ = tx.send(BgMsg::Status(format!("Wireless ADB connected ({}) - you can unplug USB now!", target)));
                let _ = tx.send(BgMsg::Progress(1.0));
            } else {
                let _ = tx.send(BgMsg::Status("Wireless connect failed (check same Wi-Fi network).".into()));
                let _ = tx.send(BgMsg::Progress(0.0));
            }
            let _ = tx.send(BgMsg::Busy(false));
        });
    }

    fn start_perf_monitor(&mut self) {
        if self.adb.serial.is_none() || self.perf_running.load(Ordering::Relaxed) {
            return;
        }
        self.perf_running.store(true, Ordering::Relaxed);
        let running = self.perf_running.clone();
        let poll_atomic = self.poll_interval_atomic.clone();
        let tx = self.tx.clone();
        let adb = self.adb.clone();
        let override_pkg = self.perf_override_pkg.clone();
        let poll_ms = self.cfg.poll_interval_ms.clamp(200, 5000);
        poll_atomic.store(poll_ms, Ordering::Relaxed);
        self.push_log(format!("[Telemetry] Live monitor started ({}ms interval).", poll_ms));
        self.status_text = "Live telemetry monitor running...".into();

        std::thread::spawn(move || {
            let mut monitor = TelemetryMonitor::new();
            while running.load(Ordering::Relaxed) {
                let t0 = Instant::now();
                let ov = if override_pkg.trim().is_empty() {
                    None
                } else {
                    Some(override_pkg.as_str())
                };
                if let Some(sample) = monitor.sample(&adb, ov) {
                    let _ = tx.send(BgMsg::PerfTick(sample));
                }
                let target_ms = poll_atomic.load(Ordering::Relaxed).clamp(200, 5000);
                let elapsed = t0.elapsed();
                let target = Duration::from_millis(target_ms);
                if elapsed < target {
                    std::thread::sleep((target - elapsed).max(Duration::from_millis(15)));
                }
            }
        });
    }

    fn open_folder(path: &std::path::Path) {
        let _ = std::fs::create_dir_all(path);
        #[cfg(windows)]
        {
            let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
        }
    }

    fn export_session_auto(&mut self) {
        if self.perf_samples.is_empty() {
            return;
        }
        let dir = self.cfg.reports_dir();
        let safe_model = if self.device_info.codename.trim().is_empty() || self.device_info.codename == "-" {
            "android".to_string()
        } else {
            self.device_info.codename.replace(' ', "_")
        };
        let fname = format!("uap_{}_{}.html", safe_model, chrono::Local::now().format("%Y%m%d_%H%M%S"));
        let html_path = dir.join(&fname);
        let csv_path = html_path.with_extension("csv");
        match (
            export_html_report(&self.perf_samples, &self.perf_summary, &self.device_info, &html_path),
            export_csv(&self.perf_samples, &csv_path),
        ) {
            (Ok(_), Ok(_)) => {
                self.push_log(format!("[Telemetry] Auto-saved HTML & CSV: {}", html_path.display()));
                self.status_text = format!("Saved report: {} (+ CSV)", fname);
            }
            (Err(e), _) | (_, Err(e)) => {
                self.push_log(format!("[ERROR] Export failed: {}", e));
                self.status_text = format!("Export failed: {}", e);
            }
        }
    }

    fn capture_screenshot_auto(&mut self) {
        if self.adb.serial.is_none() {
            return;
        }
        let dir = self.cfg.screenshots_dir();
        let fname = format!("uap_screen_{}.png", chrono::Local::now().format("%Y%m%d_%H%M%S"));
        let path = dir.join(&fname);
        let adb = self.adb.clone();
        let tx = self.tx.clone();
        self.status_text = "Capturing screenshot...".into();
        std::thread::spawn(move || match adb.capture_screenshot(&path) {
            Ok(out) => {
                let _ = tx.send(BgMsg::Log(format!("[OK] Screenshot saved: {}", out)));
                let _ = tx.send(BgMsg::Status(format!("Screenshot saved: {}", fname)));
            }
            Err(e) => {
                let _ = tx.send(BgMsg::Log(format!("[FAIL] Screenshot: {}", e)));
                let _ = tx.send(BgMsg::Status(format!("Screenshot failed: {}", e)));
            }
        });
    }

    fn draw_modal_scrim(&self, ctx: &egui::Context, id: &str) {
        let screen = ctx.screen_rect();
        let scrim = if self.cfg.dark_mode {
            Color32::from_rgba_unmultiplied(6, 7, 10, 215)
        } else {
            Color32::from_rgba_unmultiplied(15, 17, 22, 165)
        };
        egui::Area::new(egui::Id::new(id))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .interactable(true)
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter().rect_filled(rect, 0.0, scrim);
            });
    }

    fn stop_perf_monitor(&mut self) {
        if self.perf_running.swap(false, Ordering::Relaxed) {
            self.push_log(format!("[Telemetry] Monitor stopped ({} samples).", self.perf_samples.len()));
            if self.cfg.auto_save_on_stop && !self.perf_samples.is_empty() {
                self.export_session_auto();
            } else {
                self.status_text = "Live monitor stopped.".into();
            }
        }
    }

    fn reset_perf_session(&mut self) {
        self.perf_samples.clear();
        self.perf_summary = SessionSummary::default();
        self.core_agg = [CoreAgg::default(); 8];
        self.cpu_cluster_agg.clear();
        self.gpu_agg.clear();
        self.npu_agg.clear();
        self.extra_agg.clear();
        self.sensor_agg.clear();
    }

    fn scan_bloat(&mut self) {
        if self.busy || self.adb.serial.is_none() {
            return;
        }
        let tx = self.tx.clone();
        let adb = self.adb.clone();
        std::thread::spawn(move || {
            let _ = tx.send(BgMsg::Busy(true));
            let _ = tx.send(BgMsg::Status("Scanning installed packages...".into()));
            let _ = tx.send(BgMsg::Progress(0.4));
            let states = scan_packages(&adb);
            let installed = states.values().filter(|v| v.as_str() == "Installed").count();
            let _ = tx.send(BgMsg::PackageStates(states));
            let _ = tx.send(BgMsg::Log(format!("[OK] Scan complete: {} curated package(s) installed.", installed)));
            let _ = tx.send(BgMsg::Progress(1.0));
            let _ = tx.send(BgMsg::Status(format!("Scan complete ({} installed)", installed)));
            let _ = tx.send(BgMsg::Busy(false));
        });
    }

    fn run_debloat(&mut self, action: String, pkgs: Vec<String>) {
        if self.busy || self.adb.serial.is_none() || pkgs.is_empty() {
            return;
        }
        let tx = self.tx.clone();
        let adb = self.adb.clone();
        std::thread::spawn(move || {
            let _ = tx.send(BgMsg::Busy(true));
            let total = pkgs.len();
            let _ = tx.send(BgMsg::Log(format!("--- Debloater: {} ({} pkg) ---", action, total)));
            let mut ok_c = 0;
            let mut fail_c = 0;
            for (i, pkg) in pkgs.into_iter().enumerate() {
                let res = match action.as_str() {
                    "disable" => disable_package(&adb, &pkg),
                    "uninstall" => uninstall_package(&adb, &pkg),
                    _ => restore_package(&adb, &pkg),
                };
                let combined = res.combined();
                let already = !res.ok && combined.to_lowercase().contains("not installed for 0");
                if res.ok || already {
                    ok_c += 1;
                    let _ = tx.send(BgMsg::Log(format!("  [OK] {}: {}", pkg, if already { "Already removed" } else { &res.stdout })));
                } else {
                    fail_c += 1;
                    let _ = tx.send(BgMsg::Log(format!("  [FAIL] {}: {}", pkg, combined)));
                }
                let _ = tx.send(BgMsg::Progress((i + 1) as f32 / total as f32));
            }
            let states = scan_packages(&adb);
            let _ = tx.send(BgMsg::PackageStates(states));
            let _ = tx.send(BgMsg::Status(format!("{}: {} OK, {} failed", action, ok_c, fail_c)));
            let _ = tx.send(BgMsg::Busy(false));
        });
    }

    // -------------------------------------------------------------------------
    // Native Engineering UI Primitives
    // -------------------------------------------------------------------------
    fn hairline(p: Palette, ui: &mut egui::Ui) {
        let rect = ui.available_rect_before_wrap();
        let y = rect.top() + 1.0;
        ui.painter().line_segment(
            [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
            Stroke::new(1.0_f32, p.border),
        );
        ui.add_space(2.0);
    }

    fn section_label(p: Palette, ui: &mut egui::Ui, title: &str) {
        ui.label(RichText::new(title).color(p.text_muted).size(10.5).strong());
        ui.add_space(6.0);
    }

    fn accent_button(&self, text: &str) -> egui::Button<'_> {
        egui::Button::new(RichText::new(text).color(Color32::from_rgb(13, 14, 17)).strong().size(12.0))
            .fill(self.accent())
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(6))
    }

    fn subtle_button(p: Palette, text: &str) -> egui::Button<'_> {
        egui::Button::new(RichText::new(text).color(p.text_primary).size(12.0))
            .fill(p.bg_card)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(CornerRadius::same(6))
    }

    fn outline_button(p: Palette, text: &str, active: bool) -> egui::Button<'_> {
        if active {
            egui::Button::new(RichText::new(text).color(Color32::from_rgb(13, 14, 17)).strong().size(12.0))
                .fill(POCO_YELLOW)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(6))
        } else {
            egui::Button::new(RichText::new(text).color(p.text_primary).size(12.0))
                .fill(Color32::TRANSPARENT)
                .stroke(Stroke::new(1.0_f32, p.border_strong))
                .corner_radius(CornerRadius::same(6))
        }
    }

    fn danger_outline_button(text: &str) -> egui::Button<'_> {
        egui::Button::new(RichText::new(text).color(DANGER).strong().size(12.0))
            .fill(DANGER.linear_multiply(0.14))
            .stroke(Stroke::new(1.0_f32, DANGER.linear_multiply(0.5)))
            .corner_radius(CornerRadius::same(6))
    }

    fn segmented_btn(&self, p: Palette, label: &str, active: bool) -> egui::Button<'_> {
        egui::Button::new(
            RichText::new(label)
                .color(if active { Color32::from_rgb(13, 14, 17) } else { p.text_secondary })
                .strong()
                .size(11.5),
        )
        .fill(if active { self.accent() } else { p.bg_card })
        .stroke(if active { Stroke::NONE } else { Stroke::new(1.0_f32, p.border) })
        .corner_radius(CornerRadius::same(5))
    }

    fn ui_telemetry_toolbar(&mut self, ui: &mut egui::Ui, title: &str) {
        let p = self.pal();
        let is_running = self.perf_running.load(Ordering::Relaxed);
        let latest = self.perf_samples.last().cloned();
        let sum = self.perf_summary.clone();

        ui.horizontal(|ui| {
            ui.label(RichText::new(title).color(p.text_primary).size(20.0).strong());
            if is_running {
                ui.label(RichText::new("● LIVE").color(SUCCESS).strong().size(11.0));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Neutral secondary utility buttons - 1-click auto-save straight to Output Folder
                if ui.add(Self::subtle_button(p, "Folder")).on_hover_text("Open UAP output folder").clicked() {
                    Self::open_folder(&self.cfg.output_root());
                }
                if ui
                    .add_enabled(!self.perf_samples.is_empty(), Self::subtle_button(p, "Export HTML+CSV"))
                    .on_hover_text("Save HTML & CSV instantly to UAP reports folder")
                    .clicked()
                {
                    self.export_session_auto();
                }
                if ui
                    .add_enabled(self.adb.serial.is_some(), Self::subtle_button(p, "Screenshot"))
                    .on_hover_text("Capture PNG instantly to UAP screenshots folder")
                    .clicked()
                {
                    self.capture_screenshot_auto();
                }
                if ui.add(Self::subtle_button(p, "Reset")).clicked() {
                    self.reset_perf_session();
                }
                if is_running {
                    if ui.add(Self::danger_outline_button("Stop")).clicked() {
                        self.stop_perf_monitor();
                    }
                } else if ui.add_enabled(self.adb.serial.is_some(), self.accent_button("Start Monitor")).clicked() {
                    self.start_perf_monitor();
                }
            });
        });

        let narrow = ui.available_width() < 860.0;
        let (t_code, curr_str, batt_str, pkg_str) = latest
            .as_ref()
            .map(|s| {
                let c = match (s.current_ma_raw.or(s.current_ma), s.voltage_v) {
                    (Some(ma), Some(v)) => format!(" · {:+.0}mA @ {:.2}V ({})", ma, v, s.charging_state.short_tag()),
                    _ => String::new(),
                };
                let b = s.battery_level.map(|l| format!(" · Batt {}%", l)).unwrap_or_default();
                (s.thermal_status, c, b, format!("{} ({})", s.package, s.cpu_cluster_mhz))
            })
            .unwrap_or((0, String::new(), String::new(), "Auto foreground app".into()));
        let t_col = if t_code == 0 {
            SUCCESS
        } else if t_code <= 2 {
            WARNING
        } else {
            DANGER
        };

        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("Thermal: {}", thermal_status_name(t_code))).color(t_col).strong().size(11.0));
            ui.label(
                RichText::new(format!("· {:.0}s ({}){}{}", sum.duration_sec, sum.samples_count, curr_str, batt_str))
                    .monospace()
                    .color(p.text_muted)
                    .size(10.5),
            );
            if !narrow {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.perf_override_pkg)
                            .desired_width(175.0)
                            .hint_text("Override pkg (optional)"),
                    );
                    ui.label(
                        RichText::new(format!(
                            "120:{}% · 90:{}% · 60:{}% · <60:{}%",
                            sum.pct_120, sum.pct_90, sum.pct_60, sum.pct_low
                        ))
                        .monospace()
                        .color(p.text_muted)
                        .size(10.5),
                    );
                });
            }
        });
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(RichText::new(format!("App: {}", pkg_str)).monospace().color(p.text_muted).size(10.5)).truncate());
            if narrow {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.perf_override_pkg)
                            .desired_width(150.0)
                            .hint_text("Override pkg"),
                    );
                    ui.label(
                        RichText::new(format!("120:{}% · 60:{}%", sum.pct_120, sum.pct_60))
                            .monospace()
                            .color(p.text_muted)
                            .size(10.5),
                    );
                });
            }
        });

        ui.add_space(8.0);
        Self::hairline(p, ui);
        ui.add_space(10.0);
    }

    // -------------------------------------------------------------------------
    // Pages
    // -------------------------------------------------------------------------
    fn ui_dashboard(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        let wide = ui.available_width() >= 760.0;
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Dashboard").color(p.text_primary).size(21.0).strong());
                ui.add_space(10.0);

                // Connection mode filter (All / USB / Wi-Fi)
                for mode in ["All", "USB", "Wi-Fi"] {
                    let act = self.conn_filter == mode;
                    if ui.add(self.segmented_btn(p, mode, act)).clicked() {
                        self.conn_filter = mode.to_string();
                        let pick = self.devices.iter().find(|d| {
                            d.state == "device"
                                && (mode == "All"
                                    || (mode == "USB" && !d.is_wireless())
                                    || (mode == "Wi-Fi" && d.is_wireless()))
                        });
                        if let Some(d) = pick {
                            if Some(&d.serial) != self.adb.serial.as_ref() {
                                self.adb.serial = Some(d.serial.clone());
                                self.refresh_devices();
                            }
                        }
                    }
                }

                let cur_label = self
                    .devices
                    .iter()
                    .find(|d| Some(&d.serial) == self.adb.serial.as_ref())
                    .map(|d| d.display_name())
                    .unwrap_or_else(|| "No device detected".into());
                egui::ComboBox::from_id_salt("dev_combo")
                    .width(if wide { 275.0 } else { 210.0 })
                    .selected_text(RichText::new(cur_label).color(p.text_primary).size(12.0))
                    .show_ui(ui, |ui| {
                        let devs: Vec<DeviceEntry> = self
                            .devices
                            .iter()
                            .filter(|d| {
                                self.conn_filter == "All"
                                    || (self.conn_filter == "USB" && !d.is_wireless())
                                    || (self.conn_filter == "Wi-Fi" && d.is_wireless())
                            })
                            .cloned()
                            .collect();
                        if devs.is_empty() {
                            ui.label(RichText::new(format!("No {} devices found", self.conn_filter)).color(p.text_muted).size(11.5));
                        }
                        for d in devs {
                            if ui.selectable_label(Some(&d.serial) == self.adb.serial.as_ref(), d.display_name()).clicked()
                                && d.state == "device"
                            {
                                self.adb.serial = Some(d.serial);
                                self.refresh_devices();
                            }
                        }
                        ui.separator();
                        if ui.selectable_label(false, "+ Auto-Connect Wi-Fi (from USB)").clicked() {
                            self.auto_connect_wireless();
                        }
                    });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_enabled(!self.busy, self.accent_button("Refresh")).clicked() {
                        self.refresh_devices();
                    }
                    let active_dev = self.devices.iter().find(|d| Some(&d.serial) == self.adb.serial.as_ref());
                    let (badge, col) = match active_dev {
                        Some(d) => (format!("● Connected ({})", d.transport_tag()), SUCCESS),
                        None if self.adb.serial.is_some() => ("● Connected".into(), SUCCESS),
                        None => ("● Disconnected".into(), DANGER),
                    };
                    ui.label(RichText::new(badge).color(col).strong().size(12.0));
                });
            });

            ui.add_space(12.0);
            Self::hairline(p, ui);
            ui.add_space(12.0);

            // Hardware Summary Strip
            let lvl = self.device_info.battery_level.map(|v| format!("{}%", v)).unwrap_or_else(|| "--%".into());
            let tmp = self.device_info.battery_temp_c.map(|v| format!("{}°C", v)).unwrap_or_else(|| "--°C".into());
            let dev_sub = if let Some(ref e) = self.conn_error {
                e.clone()
            } else {
                format!("{}  ·  {}", self.device_info.hyperos_version, self.device_info.codename)
            };
            ui.columns(3, |cols| {
                cols[0].horizontal(|ui| {
                    ui.label(RichText::new("DEVICE & OS").color(p.text_muted).size(10.0).strong());
                    if self.adb.serial.is_some() {
                        let oem_lbl = if self.device_info.is_hyperos { "HYPEROS" } else { "ANDROID" };
                        let oem_col = if self.device_info.is_hyperos { POCO_YELLOW } else { p.text_muted };
                        ui.label(RichText::new(oem_lbl).monospace().color(oem_col).strong().size(9.5));
                    }
                });
                cols[0].add_space(3.0);
                cols[0].label(RichText::new(&self.device_info.model).color(p.text_primary).size(16.5).strong());
                cols[0].label(RichText::new(dev_sub).color(p.text_secondary).size(11.0));

                cols[1].label(RichText::new("BATTERY & THERMALS").color(p.text_muted).size(10.0).strong());
                cols[1].add_space(3.0);
                cols[1].label(
                    RichText::new(format!("{} · {}", lvl, self.device_info.battery_status))
                        .color(p.text_primary)
                        .size(16.5)
                        .strong(),
                );
                cols[1].label(
                    RichText::new(format!("Temp {} · Health: {}", tmp, self.device_info.battery_health))
                        .color(p.text_secondary)
                        .size(11.0),
                );

                cols[2].label(RichText::new("STORAGE & PLATFORM").color(p.text_muted).size(10.0).strong());
                cols[2].add_space(3.0);
                cols[2].label(RichText::new(&self.device_info.storage_summary).color(p.text_primary).size(16.5).strong());
                let hz_tag = if self.device_info.max_refresh_hz > 0 {
                    format!(" · {}Hz", self.device_info.max_refresh_hz)
                } else {
                    String::new()
                };
                cols[2].label(
                    RichText::new(format!("{} · Android {}{}", self.device_info.soc, self.device_info.android_version, hz_tag))
                        .color(p.text_secondary)
                        .size(11.0),
                );
            });

            ui.add_space(16.0);
            Self::hairline(p, ui);
            ui.add_space(12.0);

            // Live Settings Readback (sanitized - zero raw "null" strings)
            Self::section_label(p, ui, "LIVE DEVICE SETTINGS");
            let s = &self.device_info.settings;
            let raw = |k: &str| s.get(k).map(|v| v.as_str()).unwrap_or("");
            let fmt_triple = |a: &str, b: &str, c: &str| -> (String, bool) {
                let (sa, ma) = sanitize_setting(a, "Default");
                let (sb, mb) = sanitize_setting(b, "Default");
                let (sc, mc) = sanitize_setting(c, "Default");
                (format!("{} / {} / {}", sa, sb, sc), ma && mb && mc)
            };
            let rr_val = fmt_triple(raw("min_refresh_rate"), raw("peak_refresh_rate"), raw("user_refresh_rate"));
            let anim_val = fmt_triple(raw("window_animation_scale"), raw("transition_animation_scale"), raw("animator_duration_scale"));
            let blur_val = match raw("disable_window_blurs").trim() {
                "1" => ("Disabled".to_string(), false),
                "0" => ("Enabled".to_string(), false),
                other => sanitize_setting(other, "Default"),
            };
            let freezer_val = sanitize_setting(raw("cached_apps_freezer"), "Default");
            let ram_ext_val = match raw("ram_expand_size").trim() {
                "0" => ("Disabled (0 GB)".to_string(), false),
                other => {
                    let (v, muted) = sanitize_setting(other, "Default");
                    if !muted && v.chars().all(|c| c.is_ascii_digit()) {
                        (format!("{} GB", v), false)
                    } else {
                        (v, muted)
                    }
                }
            };
            let msa_val = sanitize_setting(raw("msa_status"), "—");

            ui.columns(2, |cols| {
                egui::Grid::new("dash_cfg_l").num_columns(2).spacing([20.0, 6.0]).show(&mut cols[0], |ui| {
                    for (k, (v, muted)) in [
                        ("Refresh Rate (min/peak/user)", rr_val),
                        ("Animation Scales", anim_val),
                        ("Window Blurs", blur_val),
                    ] {
                        ui.label(RichText::new(k).color(p.text_secondary).size(11.5));
                        let col = if muted { p.text_muted } else { p.text_primary };
                        ui.label(RichText::new(v).monospace().color(col).strong().size(11.5));
                        ui.end_row();
                    }
                });
                egui::Grid::new("dash_cfg_r").num_columns(2).spacing([20.0, 6.0]).show(&mut cols[1], |ui| {
                    for (k, (v, muted)) in [
                        ("Cached Apps Freezer", freezer_val),
                        ("Virtual RAM Extension", ram_ext_val),
                        ("System Ads (MSA)", msa_val),
                    ] {
                        ui.label(RichText::new(k).color(p.text_secondary).size(11.5));
                        let col = if muted { p.text_muted } else { p.text_primary };
                        ui.label(RichText::new(v).monospace().color(col).strong().size(11.5));
                        ui.end_row();
                    }
                });
            });

            ui.add_space(16.0);
            Self::hairline(p, ui);
            ui.add_space(12.0);

            // Target Refresh Rate Picker + Profiles
            ui.horizontal(|ui| {
                ui.label(RichText::new("PROFILES").color(p.text_muted).size(10.5).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for (lbl, hz) in [("144Hz", 144u32), ("120Hz", 120), ("90Hz", 90), ("60Hz", 60), ("Auto", 0)] {
                        let sel = self.cfg.target_refresh_hz == hz;
                        let text = if hz == 0 {
                            if self.device_info.max_refresh_hz > 0 {
                                format!("Auto ({}Hz)", self.device_info.max_refresh_hz)
                            } else {
                                "Auto".to_string()
                            }
                        } else {
                            lbl.to_string()
                        };
                        if ui.add(self.segmented_btn(p, &text, sel)).clicked() {
                            self.cfg.target_refresh_hz = hz;
                            let _ = self.cfg.save();
                        }
                    }
                    ui.label(RichText::new("Target Hz:").color(p.text_muted).size(11.0));
                });
            });
            ui.add_space(10.0);

            let cols_n = if wide { 4 } else { 2 };
            for chunk in PRESETS.chunks(cols_n) {
                ui.columns(chunk.len(), |cols| {
                    for (idx, preset) in chunk.iter().enumerate() {
                        let ui = &mut cols[idx];
                        let is_active = self.active_preset.as_deref() == Some(preset.name);
                        egui::Frame::NONE
                            .fill(p.bg_card)
                            .stroke(Stroke::new(
                                1.0_f32,
                                if is_active { POCO_YELLOW.linear_multiply(0.8) } else { p.border },
                            ))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(egui::Margin::same(12))
                            .show(ui, |ui| {
                                ui.set_min_width((ui.available_width() - 4.0).max(120.0));
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(preset.name).color(p.text_primary).strong().size(13.0));
                                    if is_active {
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            ui.label(RichText::new("ACTIVE").monospace().color(POCO_YELLOW).strong().size(9.5));
                                        });
                                    }
                                });
                                ui.add_space(4.0);
                                ui.label(RichText::new(preset.description).color(p.text_secondary).size(11.0));
                                ui.add_space(10.0);
                                let btn_lbl = if is_active {
                                    format!("Re-Apply {}", preset.name)
                                } else {
                                    format!("Apply {}", preset.name)
                                };
                                if ui
                                    .add_enabled(
                                        !self.busy && self.adb.serial.is_some(),
                                        Self::outline_button(p, &btn_lbl, is_active),
                                    )
                                    .clicked()
                                {
                                    self.confirm_modal = Some((
                                        format!("Apply {}", preset.name),
                                        format!("Apply '{}' profile ({}Hz) to {}?", preset.name, self.effective_target_hz(), self.device_info.model),
                                        ConfirmAction::ApplyPreset(preset.name.to_string()),
                                    ));
                                }
                            });
                    }
                });
                ui.add_space(10.0);
            }

            ui.add_space(8.0);
            Self::hairline(p, ui);
            ui.add_space(12.0);

            ui.horizontal(|ui| {
                if ui.add(Self::subtle_button(p, "Export Diagnostic Snapshot (.json)")).clicked() {
                    let fname = format!("uap_snapshot_{}.json", chrono::Local::now().format("%Y%m%d_%H%M%S"));
                    let path = self.cfg.snapshots_dir().join(&fname);
                    match export_snapshot(&self.device_info, &self.package_states, &path) {
                        Ok(_) => {
                            self.push_log(format!("[OK] Saved snapshot: {}", path.display()));
                            self.status_text = format!("Snapshot saved: {}", fname);
                        }
                        Err(e) => self.push_log(format!("[ERROR] Export failed: {}", e)),
                    }
                }
                if ui.add(Self::subtle_button(p, "Open Output Folder")).clicked() {
                    Self::open_folder(&self.cfg.output_root());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_enabled(!self.busy && self.adb.serial.is_some(), Self::danger_outline_button("Revert All to Stock")).clicked() {
                        self.confirm_modal = Some((
                            "Revert All Tweaks".into(),
                            "Reset refresh rate, animations, blurs, Virtual RAM, freezer, perf mode, and telemetry back to stock defaults?".into(),
                            ConfirmAction::RevertAll,
                        ));
                    }
                    ui.add_space(6.0);
                    if ui.add_enabled(!self.busy && self.adb.serial.is_some(), Self::subtle_button(p, "Exit Dev Mode (Safe)")).clicked() {
                        self.confirm_modal = Some((
                            "Exit Developer Mode".into(),
                            "Turn off Wireless Debugging, USB Debugging, and Developer Options on your phone so sensitive apps (banking, e-wallet, government, anti-cheat) work normally again?\n\nNote: This disconnects UAP. If you used Wireless ADB (TCP/IP 5555), restart your phone once to fully close the port.".into(),
                            ConfirmAction::ExitDevMode,
                        ));
                    }
                });
            });
        });
    }

    fn ui_monitor(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        self.ui_telemetry_toolbar(ui, "Live Monitor");
        let latest = self.perf_samples.last().cloned();
        let sum = self.perf_summary.clone();

        // Baseline + Quick Chart Window Zoom (60s / 120s / 180s / 300s)
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(!self.perf_samples.is_empty(), Self::subtle_button(p, "Pin Baseline")).clicked() {
                self.baseline_summary = Some(sum.clone());
                self.status_text = format!("Baseline pinned ({} avg FPS).", sum.avg_fps);
            }
            if let Some(ref base) = self.baseline_summary.clone() {
                if ui.add(Self::subtle_button(p, "Clear")).clicked() {
                    self.baseline_summary = None;
                } else {
                    let dfps = sum.avg_fps - base.avg_fps;
                    let dlow = sum.low_1pct_fps - base.low_1pct_fps;
                    let fps_col = if dfps >= 0.0 { SUCCESS } else { DANGER };
                    ui.label(
                        RichText::new(format!("vs Baseline:  FPS {:+.1}  ·  1% Low {:+.1}", dfps, dlow))
                            .monospace()
                            .color(fps_col)
                            .strong()
                            .size(11.0),
                    );
                    if let (Some(c1), Some(c0)) = (sum.peak_cpu_temp_c, base.peak_cpu_temp_c) {
                        let dt = c1 - c0;
                        let tc = if dt <= 0.0 { SUCCESS } else { WARNING };
                        ui.label(RichText::new(format!("·  CPU {:+.1}C", dt)).monospace().color(tc).size(11.0));
                    }
                    if let (Some(p1), Some(p0)) = (sum.avg_power_w, base.avg_power_w) {
                        let dp = p1 - p0;
                        let pc = if dp <= 0.0 { SUCCESS } else { WARNING };
                        ui.label(RichText::new(format!("·  Power {:+.2}W", dp)).monospace().color(pc).size(11.0));
                    }
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for sec in [600usize, 300, 180, 120, 60] {
                    let sel = self.cfg.chart_window_sec == sec;
                    if ui.add(self.segmented_btn(p, &format!("{}s", sec), sel)).clicked() {
                        self.cfg.chart_window_sec = sec;
                        let _ = self.cfg.save();
                    }
                }
                ui.label(RichText::new("Window:").color(p.text_muted).size(11.0));
            });
        });
        ui.add_space(6.0);

        // Responsive KPI Strip (strict monochrome monospace values, zero rainbow clutter)
        let wide_kpi = ui.available_width() >= 780.0;
        let s = latest.as_ref();
        let fps_v = s.map(|x| if x.fps > 0.0 { format!("{:.1}", x.fps) } else { "IDLE".into() }).unwrap_or_else(|| "--".into());
        let ft_v = s.map(|x| if x.frame_time_ms > 0.0 { format!("{:.1} ms", x.frame_time_ms) } else { "-- ms".into() }).unwrap_or_else(|| "-- ms".into());
        let cpu_v = s.map(|x| format!("{:.0}% · {:.2} GHz", x.cpu_pct, x.cpu_max_mhz as f32 / 1000.0)).unwrap_or_else(|| "-- %".into());
        let ct = s.and_then(|x| x.cpu_temp_c).map(|t| format!("{:.1} C", t)).unwrap_or_else(|| "--".into());
        let gt = s.and_then(|x| x.gpu_temp_c).map(|t| format!("{:.1} C", t)).unwrap_or_else(|| "--".into());
        let pwr_v = s.and_then(|x| x.power_w).map(|w| format!("{:.2} W", w)).unwrap_or_else(|| "-- W".into());
        let fpw = sum.fps_per_watt.map(|e| format!(" · {:.1} FPS/W", e)).unwrap_or_default();
        let sk = s.and_then(|x| x.skin_temp_c).map(|t| format!("{:.1} C", t)).unwrap_or_else(|| "--".into());
        let bt = s.and_then(|x| x.battery_temp_c).map(|t| format!("{:.1} C", t)).unwrap_or_else(|| "--".into());
        let ram_v = s.map(|x| format!("{:.1} / {:.1} GB", x.ram_used_mb / 1024.0, x.ram_total_mb / 1024.0)).unwrap_or_else(|| "-- GB".into());
        let app_r = s.and_then(|x| x.app_ram_mb).map(|m| format!("{:.0} MB", m)).unwrap_or_else(|| "-- MB".into());

        let fps_col = match s.map(|x| x.fps) {
            Some(f) if f > 0.0 && f < 45.0 => DANGER,
            Some(f) if f > 0.0 && f < 58.0 => WARNING,
            Some(f) if f > 0.0 => POCO_YELLOW,
            _ => p.text_primary,
        };
        let draw_kpi = |ui: &mut egui::Ui, lbl: &str, val: &str, col: Color32, sz: f32, sub: &str| {
            ui.label(RichText::new(lbl).color(p.text_muted).size(9.5).strong());
            ui.label(RichText::new(val).monospace().color(col).size(sz).strong());
            ui.label(RichText::new(sub).monospace().color(p.text_secondary).size(10.5));
        };

        let chg_state = s.map(|x| x.charging_state).unwrap_or(ChargingState::Unknown);
        let pwr_lbl = if chg_state.is_external_power() {
            "BATTERY POWER (NET)"
        } else {
            "BATTERY POWER"
        };
        let pwr_col = if chg_state.is_external_power() { WARNING } else { p.text_primary };

        if wide_kpi {
            ui.columns(5, |cols| {
                draw_kpi(&mut cols[0], "LIVE FPS", &fps_v, fps_col, 22.0, &format!("Avg {} · 1% {} · Pk {}", sum.avg_fps, sum.low_1pct_fps, sum.max_fps));
                draw_kpi(&mut cols[1], "FRAME PACING", &ft_v, p.text_primary, 22.0, &format!("P99 {}ms · Miss {} · Jk {}", sum.p99_frame_time_ms, sum.total_missed_frames, sum.total_janks));
                draw_kpi(&mut cols[2], "CPU & CLOCK", &cpu_v, p.text_primary, 19.0, &format!("CPU {} · GPU {}", ct, gt));
                draw_kpi(&mut cols[3], pwr_lbl, &pwr_v, pwr_col, 22.0, &format!("Skin {} · Batt {}{}", sk, bt, fpw));
                draw_kpi(&mut cols[4], "MEMORY", &ram_v, p.text_primary, 19.0, &format!("Game PSS: {}", app_r));
            });
        } else {
            ui.columns(3, |cols| {
                draw_kpi(&mut cols[0], "LIVE FPS", &fps_v, fps_col, 20.0, &format!("Avg {} · 1% {}", sum.avg_fps, sum.low_1pct_fps));
                draw_kpi(&mut cols[1], "FRAME PACING", &ft_v, p.text_primary, 20.0, &format!("P99 {}ms · Miss {} · Jk {}", sum.p99_frame_time_ms, sum.total_missed_frames, sum.total_janks));
                draw_kpi(&mut cols[2], "CPU & CLOCK", &cpu_v, p.text_primary, 17.5, &format!("CPU {} · GPU {}", ct, gt));
            });
            ui.add_space(6.0);
            ui.columns(2, |cols| {
                draw_kpi(&mut cols[0], pwr_lbl, &pwr_v, pwr_col, 19.0, &format!("Skin {} · Batt {}{}", sk, bt, fpw));
                draw_kpi(&mut cols[1], "MEMORY", &ram_v, p.text_primary, 17.5, &format!("Game PSS: {}", app_r));
            });
        }

        ui.add_space(8.0);
        Self::hairline(p, ui);
        ui.add_space(8.0);

        let win_f = self.cfg.chart_window_sec.max(30) as f64;
        let latest_t = self.perf_samples.last().map(|s| s.timestamp).unwrap_or(0.0);
        let min_t = latest_t - win_f;
        let slice: Vec<&PerfSample> = self
            .perf_samples
            .iter()
            .filter(|s| s.timestamp >= min_t)
            .collect();

        let avail_h = ui.available_height().max(240.0);
        let each_h = ((avail_h - 76.0) / 3.0).max(70.0);

        let cur_fps = latest.as_ref().map(|s| if s.fps > 0.0 { format!("{:.1}", s.fps) } else { "IDLE".into() }).unwrap_or_else(|| "--".into());
        let cur_cpu = latest.as_ref().map(|s| format!("{:.0}%", s.cpu_pct)).unwrap_or_else(|| "--".into());
        let cur_ct = latest.as_ref().and_then(|s| s.cpu_temp_c).map(|t| format!("{:.1}C", t)).unwrap_or_else(|| "--".into());
        let cur_gt = latest.as_ref().and_then(|s| s.gpu_temp_c).map(|t| format!("{:.1}C", t)).unwrap_or_else(|| "--".into());
        let cur_pw = latest.as_ref().and_then(|s| s.power_w).map(|w| format!("{:.2}W", w)).unwrap_or_else(|| "--".into());
        let cur_sk = latest.as_ref().and_then(|s| s.skin_temp_c).map(|t| format!("{:.1}C", t)).unwrap_or_else(|| "--".into());
        let cur_bt = latest.as_ref().and_then(|s| s.battery_temp_c).map(|t| format!("{:.1}C", t)).unwrap_or_else(|| "--".into());

        // Prevent Y-axis '0' colliding with leftmost X-axis '-win_f' tick label
        let x_edge_guard = -win_f + (win_f * 0.06);

        // Chart 1: FPS
        ui.horizontal(|ui| {
            ui.label(RichText::new("FPS").color(p.text_muted).size(11.5).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let jk_col = if sum.total_janks > 0 { DANGER } else { p.text_muted };
                ui.label(RichText::new(format!("Janks {}", sum.total_janks)).monospace().color(jk_col).size(11.0));
                ui.add_space(10.0);
                ui.label(RichText::new(format!("1% Low {}", sum.low_1pct_fps)).monospace().color(p.text_secondary).size(11.0));
                ui.add_space(10.0);
                ui.label(RichText::new(format!("Avg {}", sum.avg_fps)).monospace().color(p.text_secondary).size(11.0));
                ui.add_space(10.0);
                ui.label(RichText::new(format!("● FPS {}", cur_fps)).monospace().color(POCO_YELLOW).size(11.0).strong());
            });
        });
        let fps_pts: PlotPoints = slice.iter().map(|s| [s.timestamp - latest_t, s.fps as f64]).collect();
        let jank_pts: PlotPoints = slice
            .iter()
            .filter(|s| s.jank_count > 0 || s.big_jank_count > 0)
            .map(|s| [s.timestamp - latest_t, s.fps as f64])
            .collect();
        Plot::new("plot_fps")
            .height(each_h)
            .include_x(-win_f)
            .include_x(0.0)
            .include_y(0.0)
            .include_y(125.0)
            .show_grid(false)
            .show_x(false)
            .show_y(false)
            .x_axis_formatter(move |mark, _range| {
                if mark.value <= x_edge_guard {
                    String::new()
                } else {
                    format!("{:.0}s", mark.value)
                }
            })
            .label_formatter(|name, val| {
                if name.is_empty() { String::new() } else { format!("{}: {:.1}", name, val.y) }
            })
            .allow_drag(false)
            .allow_zoom(false)
            .allow_scroll(false)
            .allow_boxed_zoom(false)
            .allow_double_click_reset(false)
            .set_margin_fraction(Vec2::new(0.0, 0.02))
            .show(ui, |plot_ui| {
                plot_ui.hline(HLine::new(120.0).color(p.border_strong).style(LineStyle::dashed_dense()));
                plot_ui.hline(HLine::new(60.0).color(p.border).style(LineStyle::dashed_dense()));
                plot_ui.line(Line::new(fps_pts).name("FPS").color(POCO_YELLOW).width(2.0_f32).fill(0.0_f32));
                plot_ui.points(Points::new(jank_pts).name("Jank FPS").color(DANGER).radius(3.5_f32));
            });

        ui.add_space(6.0);

        // Chart 2: CPU & SoC Thermals
        ui.horizontal(|ui| {
            ui.label(RichText::new("CPU & SoC Thermals").color(p.text_muted).size(11.5).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(format!("● GPU {}", cur_gt)).monospace().color(p.series_d).size(11.0));
                ui.add_space(10.0);
                ui.label(RichText::new(format!("● CPU {}", cur_ct)).monospace().color(p.series_a).size(11.0));
                ui.add_space(10.0);
                ui.label(RichText::new(format!("● Load {}", cur_cpu)).monospace().color(p.series_b).size(11.0).strong());
            });
        });
        let cpu_pts: PlotPoints = slice.iter().map(|s| [s.timestamp - latest_t, s.cpu_pct as f64]).collect();
        let ct_pts: PlotPoints = slice.iter().filter_map(|s| s.cpu_temp_c.map(|t| [s.timestamp - latest_t, t as f64])).collect();
        let gt_pts: PlotPoints = slice.iter().filter_map(|s| s.gpu_temp_c.map(|t| [s.timestamp - latest_t, t as f64])).collect();
        Plot::new("plot_cpu")
            .height(each_h)
            .include_x(-win_f)
            .include_x(0.0)
            .include_y(0.0)
            .include_y(105.0)
            .show_grid(false)
            .show_x(false)
            .show_y(false)
            .x_axis_formatter(move |mark, _range| {
                if mark.value <= x_edge_guard {
                    String::new()
                } else {
                    format!("{:.0}s", mark.value)
                }
            })
            .label_formatter(|name, val| {
                if name.is_empty() { String::new() } else { format!("{}: {:.1}", name, val.y) }
            })
            .allow_drag(false)
            .allow_zoom(false)
            .allow_scroll(false)
            .allow_boxed_zoom(false)
            .allow_double_click_reset(false)
            .set_margin_fraction(Vec2::new(0.0, 0.02))
            .show(ui, |plot_ui| {
                plot_ui.line(Line::new(cpu_pts).name("CPU %").color(p.series_b).width(1.8_f32).fill(0.0_f32));
                plot_ui.line(Line::new(ct_pts).name("CPU C").color(p.series_a).width(1.9_f32));
                plot_ui.line(Line::new(gt_pts).name("GPU C").color(p.series_d).width(1.7_f32));
            });

        ui.add_space(6.0);

        // Chart 3: Power & Skin/Battery Temps
        ui.horizontal(|ui| {
            ui.label(RichText::new("Power & Chassis Thermals").color(p.text_muted).size(11.5).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(format!("● Batt {}", cur_bt)).monospace().color(p.series_c).size(11.0));
                ui.add_space(10.0);
                ui.label(RichText::new(format!("● Skin {}", cur_sk)).monospace().color(p.series_a).size(11.0));
                ui.add_space(10.0);
                ui.label(RichText::new(format!("● Power {}", cur_pw)).monospace().color(p.series_b).size(11.0).strong());
            });
        });
        let pw_pts: PlotPoints = slice.iter().filter_map(|s| s.power_w.map(|w| [s.timestamp - latest_t, w as f64])).collect();
        let sk_pts: PlotPoints = slice.iter().filter_map(|s| s.skin_temp_c.map(|t| [s.timestamp - latest_t, t as f64])).collect();
        let bt_pts: PlotPoints = slice.iter().filter_map(|s| s.battery_temp_c.map(|t| [s.timestamp - latest_t, t as f64])).collect();
        Plot::new("plot_pwr")
            .height(each_h)
            .include_x(-win_f)
            .include_x(0.0)
            .include_y(0.0)
            .include_y(60.0)
            .show_grid(false)
            .show_x(false)
            .show_y(false)
            .x_axis_formatter(move |mark, _range| {
                if mark.value <= x_edge_guard {
                    String::new()
                } else {
                    format!("{:.0}s", mark.value)
                }
            })
            .label_formatter(|name, val| {
                if name.is_empty() { String::new() } else { format!("{}: {:.2}", name, val.y) }
            })
            .allow_drag(false)
            .allow_zoom(false)
            .allow_scroll(false)
            .allow_boxed_zoom(false)
            .allow_double_click_reset(false)
            .set_margin_fraction(Vec2::new(0.0, 0.02))
            .show(ui, |plot_ui| {
                plot_ui.line(Line::new(pw_pts).name("Power W").color(p.series_b).width(1.8_f32).fill(0.0_f32));
                plot_ui.line(Line::new(sk_pts).name("Skin C").color(p.series_a).width(1.8_f32));
                plot_ui.line(Line::new(bt_pts).name("Batt C").color(p.series_c).width(1.7_f32));
            });
    }

    fn fixed_cell(ui: &mut egui::Ui, width: f32, text: RichText, align: egui::Align) {
        ui.allocate_ui_with_layout(
            Vec2::new(width, 21.0),
            egui::Layout::left_to_right(egui::Align::Center).with_main_align(align),
            |ui| {
                ui.add(egui::Label::new(text).truncate());
            },
        );
    }

    fn ui_sensors(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        self.ui_telemetry_toolbar(ui, "Hardware Sensors");
        let latest = self.perf_samples.last().cloned();
        let wide = ui.available_width() >= 860.0;
        let mmode = self.sensor_metric;

        // Top View Mode + Metric Mode Switcher
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("View:").color(p.text_muted).size(11.5).strong());
            for (mode, lbl) in [
                (SensorViewMode::Grid, "Telemetry Grid"),
                (SensorViewMode::Graphs, "Per-Core & SoC Graphs"),
                (SensorViewMode::ThermalMap, "Thermal Map"),
            ] {
                let act = self.sensor_view == mode;
                if ui.add(self.segmented_btn(p, lbl, act)).clicked() {
                    self.sensor_view = mode;
                }
            }
            ui.add_space(12.0);
            ui.label(RichText::new("Values:").color(p.text_muted).size(11.5).strong());
            for (m, lbl) in [
                (SensorMetricMode::Live, "Live"),
                (SensorMetricMode::Avg, "Avg"),
                (SensorMetricMode::Peak, "Peak"),
                (SensorMetricMode::All, "All (Cur/Avg/Peak)"),
            ] {
                let act = self.sensor_metric == m;
                if ui.add(self.segmented_btn(p, lbl, act)).clicked() {
                    self.sensor_metric = m;
                }
            }
        });
        ui.add_space(8.0);
        Self::hairline(p, ui);
        ui.add_space(10.0);

        let src_badge = |ui: &mut egui::Ui, src: SensorSource| {
            let col = match src {
                SensorSource::HalDirect | SensorSource::SysfsDirect => SUCCESS,
                SensorSource::ClusterZone | SensorSource::Calculated => WARNING,
                SensorSource::Unavailable => p.text_muted,
            };
            egui::Frame::NONE
                .fill(p.bg_card)
                .stroke(Stroke::new(1.0_f32, p.border))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(egui::Margin::symmetric(5, 1))
                .show(ui, |ui| {
                    ui.label(RichText::new(src.tag()).monospace().color(col).strong().size(9.5))
                        .on_hover_text(src.label());
                });
        };

        let cpu_src = latest.as_ref().map(|s| s.cpu_temp_source).unwrap_or(SensorSource::Unavailable);
        let gpu_src = latest.as_ref().map(|s| s.gpu_temp_source).unwrap_or(SensorSource::Unavailable);
        let pwr_src = latest.as_ref().map(|s| s.power_source).unwrap_or(SensorSource::Unavailable);
        let chg_st = latest.as_ref().map(|s| s.charging_state).unwrap_or(ChargingState::Unknown);

        // 4-Column Monochromatic Hardware Health Strip (semantic color ONLY on thermal thresholds)
        let cpu_agg = self.sensor_agg.get("cpu_peak").copied().unwrap_or_default();
        let gpu_agg_pk = self.sensor_agg.get("gpu_peak").copied().unwrap_or_default();
        let pwr_agg = self.sensor_agg.get("power_w").copied().unwrap_or_default();
        let ma_agg = self.sensor_agg.get("current_ma").copied().unwrap_or_default();
        let skin_agg = self.sensor_agg.get("skin_temp").copied().unwrap_or_default();
        let batt_agg = self.sensor_agg.get("batt_temp").copied().unwrap_or_default();

        let cpu_t_val = if cpu_agg.count > 0 { Some(cpu_agg.pick(mmode)) } else { None };
        let gpu_t_val = if gpu_agg_pk.count > 0 { Some(gpu_agg_pk.pick(mmode)) } else { None };
        let pwr_val = if pwr_agg.count > 0 { Some(pwr_agg.pick(mmode)) } else { None };
        let ma_val = if ma_agg.count > 0 { Some(ma_agg.pick(mmode)) } else { None };

        let strip_cols = if wide { 4 } else { 2 };
        let strip_items: [(&str, String, Color32, String); 4] = [
            (
                "CPU PACKAGE",
                latest
                    .as_ref()
                    .map(|s| format!("{:>3.0}%  {:.2} GHz", s.cpu_pct, s.cpu_max_mhz as f32 / 1000.0))
                    .unwrap_or_else(|| " --%  -.-- GHz".into()),
                p.text_primary,
                cpu_t_val
                    .map(|t| {
                        let headroom = (85.0 - t).max(0.0);
                        format!("Hot {:>4.1}C  |  Headroom {:>2.0}C", t, headroom)
                    })
                    .unwrap_or_else(|| "Hot --.-C  |  Headroom --C".into()),
            ),
            (
                "GPU & RENDERER",
                {
                    let util_s = latest.as_ref().and_then(|s| s.gpu_util_pct);
                    let clk_s = latest.as_ref().and_then(|s| s.gpu_clock_mhz);
                    match (gpu_t_val, util_s, clk_s) {
                        (Some(t), Some(u), _) => format!("{:>4.1} C  {:>3.0}%", t, u),
                        (Some(t), None, Some(c)) => format!("{:>4.1} C  {:>4} MHz", t, c),
                        (Some(t), None, None) => format!("{:>4.1} C", t),
                        (None, Some(u), _) => format!("{:>3.0}%", u),
                        (None, None, Some(c)) => format!("{:>4} MHz", c),
                        (None, None, None) => "--.- C".into(),
                    }
                },
                gpu_t_val.map(|t| semantic_temp_text(p, t)).unwrap_or(p.text_primary),
                latest
                    .as_ref()
                    .map(|s| {
                        let short_gpu = s.gpu_model.split(',').next().unwrap_or("GPU").trim();
                        let base = if short_gpu.is_empty() {
                            format!("{}z", self.gpu_agg.len())
                        } else {
                            format!("{} ({}z)", short_gpu, self.gpu_agg.len())
                        };
                        match (s.gpu_clock_mhz, s.gpu_vram_mb) {
                            (Some(c), Some(v)) => format!("{}  |  {} MHz  |  VRAM {:>4.0} MB", base, c, v),
                            (Some(c), None) => format!("{}  |  {} MHz", base, c),
                            (None, Some(v)) => format!("{}  |  VRAM {:>4.0} MB", base, v),
                            (None, None) => base,
                        }
                    })
                    .unwrap_or_else(|| "Detecting GPU...".into()),
            ),
            (
                if chg_st.is_external_power() { "BATTERY POWER (NET)" } else { "BATTERY POWER" },
                pwr_val.map(|w| format!("{:>5.2} W", w)).unwrap_or_else(|| " -.-- W".into()),
                if chg_st.is_external_power() { WARNING } else { p.text_primary },
                ma_val
                    .map(|ma| {
                        let raw_s = latest
                            .as_ref()
                            .and_then(|s| s.current_ma_raw)
                            .map(|r| format!("{:>+5.0} mA", r))
                            .unwrap_or_else(|| format!("{:>4.0} mA", ma));
                        if chg_st.is_external_power() {
                            format!("{}  |  {} (unplug for SoC draw)", raw_s, chg_st.short_tag())
                        } else {
                            let pct_hr = (ma / 6000.0) * 100.0;
                            format!("{}  |  ~{:>2.0}%/hr est", raw_s, pct_hr)
                        }
                    })
                    .unwrap_or_else(|| "---- mA  |  ~--%/hr est".into()),
            ),
            (
                "MEMORY & SWAP",
                latest
                    .as_ref()
                    .map(|s| {
                        let pct = if s.memory.total_mb > 0.0 {
                            (s.memory.used_mb / s.memory.total_mb) * 100.0
                        } else {
                            0.0
                        };
                        format!("{:>4.1}/{:.1} GB ({:>2.0}%)", s.memory.used_mb / 1024.0, s.memory.total_mb / 1024.0, pct)
                    })
                    .unwrap_or_else(|| "--.-/--.- GB (--%)".into()),
                p.text_primary,
                latest
                    .as_ref()
                    .map(|s| {
                        let pss = s.app_ram_mb.map(|v| format!("{:>4.0} MB", v)).unwrap_or_else(|| "---- MB".into());
                        format!("ZRAM {:>4.1} GB  |  PSS {}", s.memory.swap_used_mb / 1024.0, pss)
                    })
                    .unwrap_or_else(|| "ZRAM --.- GB  |  PSS ---- MB".into()),
            ),
        ];

        for chunk in strip_items.chunks(strip_cols) {
            ui.columns(chunk.len(), |cols| {
                for (i, (lbl, val, col, sub)) in chunk.iter().enumerate() {
                    cols[i].label(RichText::new(*lbl).color(p.text_muted).size(10.0).strong());
                    cols[i].label(RichText::new(val).monospace().color(*col).size(20.0).strong());
                    cols[i].add(egui::Label::new(RichText::new(sub).monospace().color(p.text_secondary).size(11.0)).truncate());
                }
            });
            if !wide {
                ui.add_space(6.0);
            }
        }

        ui.add_space(10.0);
        Self::hairline(p, ui);
        ui.add_space(10.0);

        match self.sensor_view {
            SensorViewMode::Graphs => {
                let win_f = self.cfg.chart_window_sec.max(30) as f64;
                let latest_t = self.perf_samples.last().map(|s| s.timestamp).unwrap_or(0.0);
                let min_t = latest_t - win_f;
                let x_edge_guard = -win_f + (win_f * 0.06);
                let slice: Vec<&PerfSample> = self
                    .perf_samples
                    .iter()
                    .filter(|s| s.timestamp >= min_t)
                    .collect();

                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    // 1. CPU0 - CPU7 Individual Core Graphs with clean framed containers & 12px gutters
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("CPU INDIVIDUAL CORE GRAPHS (CPU0 - CPU7)").color(p.text_muted).strong().size(11.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new("● Temp C").color(p.series_a).size(11.0));
                            ui.add_space(10.0);
                            ui.label(RichText::new("● Load %").color(p.series_c).size(11.0));
                        });
                    });
                    ui.add_space(8.0);

                    let core_cols = if wide { 4 } else { 2 };
                    for row_start in (0..8).step_by(core_cols) {
                        let count = (8 - row_start).min(core_cols);
                        ui.scope(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(12.0, 10.0);
                            ui.columns(count, |cols| {
                                for (offset, col_ui) in cols.iter_mut().enumerate().take(count) {
                                    let cid = row_start + offset;
                                    let ca = self.core_agg[cid];
                                    let load_v = if ca.load.count > 0 { ca.load.pick(mmode) } else { 0.0 };
                                    let mhz_v = if ca.mhz.count > 0 { ca.mhz.pick(mmode) as u32 } else { 0 };
                                    let tmp_v = if ca.temp.count > 0 { Some(ca.temp.pick(mmode)) } else { None };
                                    let t_col = tmp_v.map(|t| semantic_temp_text(p, t)).unwrap_or(p.text_muted);

                                    egui::Frame::NONE
                                        .fill(p.bg_card)
                                        .stroke(Stroke::new(1.0_f32, p.border))
                                        .corner_radius(CornerRadius::same(6))
                                        .inner_margin(egui::Margin::same(10))
                                        .show(col_ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(RichText::new(format!("CPU{}", cid)).monospace().color(p.text_primary).strong().size(13.0));
                                                ui.label(RichText::new(format!("{:>3.0}%", load_v)).monospace().color(p.text_secondary).size(12.0));
                                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                    let ts = if ca.temp.count > 0 {
                                                        format!("{:>4.1}C (pk {:>2.0})", tmp_v.unwrap_or(0.0), ca.temp.max)
                                                    } else {
                                                        "--.-C (pk --)".into()
                                                    };
                                                    ui.label(RichText::new(ts).monospace().color(t_col).strong().size(11.5));
                                                });
                                            });
                                            ui.label(
                                                RichText::new(format!(
                                                    "{:>4} MHz  ·  Avg {:>2.0}% / {:>4.1}C",
                                                    mhz_v,
                                                    ca.load.avg(),
                                                    ca.temp.avg()
                                                ))
                                                .monospace()
                                                .color(p.text_muted)
                                                .size(10.5),
                                            );
                                            ui.add_space(4.0);

                                            let load_pts: PlotPoints = slice
                                                .iter()
                                                .filter_map(|s| s.cores.get(cid).map(|cm| [s.timestamp - latest_t, cm.load_pct as f64]))
                                                .collect();
                                            let temp_pts: PlotPoints = slice
                                                .iter()
                                                .filter_map(|s| s.cores.get(cid).and_then(|cm| cm.temp_c.map(|t| [s.timestamp - latest_t, t as f64])))
                                                .collect();

                                            Plot::new(format!("core_plot_{}", cid))
                                                .height(86.0)
                                                .include_x(-win_f)
                                                .include_x(0.0)
                                                .include_y(0.0)
                                                .include_y(105.0)
                                                .show_grid(false)
                                                .show_x(false)
                                                .show_y(false)
                                                .show_axes([false, true])
                                                .label_formatter(|name, val| {
                                                    if name.is_empty() { String::new() } else { format!("{}: {:.1}", name, val.y) }
                                                })
                                                .allow_drag(false)
                                                .allow_zoom(false)
                                                .allow_scroll(false)
                                                .allow_boxed_zoom(false)
                                                .allow_double_click_reset(false)
                                                .set_margin_fraction(Vec2::new(0.0, 0.02))
                                                .show(ui, |plot_ui| {
                                                    plot_ui.line(Line::new(load_pts).name("Load %").color(p.series_c).width(1.5_f32).fill(0.0_f32));
                                                    plot_ui.line(Line::new(temp_pts).name("Temp C").color(p.series_a).width(1.7_f32));
                                                });
                                        });
                                }
                            });
                        });
                        ui.add_space(12.0);
                    }

                    Self::hairline(p, ui);
                    ui.add_space(10.0);

                    // 2. GPU Per-Zone Individual Thermal Graph (tight dynamic Y-range so peaks & valleys pop clearly)
                    let gpu_palette = [p.series_a, p.series_b, p.series_c, p.series_d, p.series_e, p.series_f];
                    let mut gpu_keys: Vec<String> = self.gpu_agg.keys().cloned().collect();
                    if gpu_keys.is_empty() {
                        gpu_keys = ["GPU0", "GPU1", "GPU2", "GPU3"].iter().map(|s| s.to_string()).collect();
                    }
                    let mut gpu_y_min = f64::INFINITY;
                    let mut gpu_y_max = f64::NEG_INFINITY;
                    for s in &slice {
                        for &t in s.gpu_temps.values() {
                            gpu_y_min = gpu_y_min.min(t as f64);
                            gpu_y_max = gpu_y_max.max(t as f64);
                        }
                    }
                    let (gpu_lo, gpu_hi) = if gpu_y_min.is_finite() && gpu_y_max.is_finite() {
                        let lo = (gpu_y_min - 2.0).floor().max(15.0);
                        let hi = (gpu_y_max + 2.0).ceil().max(lo + 8.0);
                        (lo, hi)
                    } else {
                        (30.0, 55.0)
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("GPU ZONE TEMPS").color(p.text_muted).strong().size(11.0));
                        ui.add_space(8.0);
                        for (i, gk) in gpu_keys.iter().enumerate() {
                            let col = gpu_palette[i % gpu_palette.len()];
                            let val = self.gpu_agg.get(gk).filter(|a| a.count > 0).map(|a| a.pick(mmode));
                            let txt = val.map(|v| format!("● {} {:>4.1}C", gk, v)).unwrap_or_else(|| format!("● {} --.-C", gk));
                            ui.label(RichText::new(txt).monospace().color(col).size(11.5));
                        }
                    });
                    ui.add_space(4.0);
                    Plot::new("gpu_zones_plot")
                        .height(175.0)
                        .include_x(-win_f)
                        .include_x(0.0)
                        .include_y(gpu_lo)
                        .include_y(gpu_hi)
                        .show_grid(false)
                        .show_x(false)
                        .show_y(false)
                        .x_axis_formatter(move |mark, _range| {
                            if mark.value <= x_edge_guard {
                                String::new()
                            } else {
                                format!("{:.0}s", mark.value)
                            }
                        })
                        .y_axis_formatter(|mark, _range| format!("{:.0}C", mark.value))
                        .label_formatter(|name, val| {
                            if name.is_empty() { String::new() } else { format!("{}: {:.1}C", name, val.y) }
                        })
                        .allow_drag(false)
                        .allow_zoom(false)
                        .allow_scroll(false)
                        .allow_boxed_zoom(false)
                        .allow_double_click_reset(false)
                        .set_margin_fraction(Vec2::new(0.0, 0.04))
                        .show(ui, |plot_ui| {
                            for (i, gk) in gpu_keys.iter().enumerate() {
                                let col = gpu_palette[i % gpu_palette.len()];
                                let pts: PlotPoints = slice
                                    .iter()
                                    .filter_map(|s| s.gpu_temps.get(gk).map(|&t| [s.timestamp - latest_t, t as f64]))
                                    .collect();
                                plot_ui.line(Line::new(pts).name(gk).color(col).width(1.9_f32));
                            }
                        });

                    ui.add_space(12.0);
                    Self::hairline(p, ui);
                    ui.add_space(10.0);

                    // 3. SoC, NPU, DDR, Modem, Video, Camera, Skin & Battery Live Graph (tight dynamic Y-range)
                    let extra_pick = |name: &str| self.extra_agg.get(name).filter(|a| a.count > 0).map(|a| a.pick(mmode));
                    let npu_pick = self.npu_agg.values().filter(|a| a.count > 0).map(|a| a.pick(mmode)).reduce(f32::max);
                    let sk_pick = if skin_agg.count > 0 { Some(skin_agg.pick(mmode)) } else { None };
                    let bt_pick = if batt_agg.count > 0 { Some(batt_agg.pick(mmode)) } else { None };

                    let mut soc_y_min = f64::INFINITY;
                    let mut soc_y_max = f64::NEG_INFINITY;
                    for s in &slice {
                        for t in [
                            s.skin_temp_c,
                            s.battery_temp_c,
                            s.npu_temps.values().copied().reduce(f32::max),
                            s.extra_temps.get("DDR").copied(),
                            s.extra_temps.get("Modem").copied(),
                            s.extra_temps.get("Video").copied(),
                            s.extra_temps.get("Cam").copied(),
                        ]
                        .into_iter()
                        .flatten()
                        {
                            soc_y_min = soc_y_min.min(t as f64);
                            soc_y_max = soc_y_max.max(t as f64);
                        }
                    }
                    let (soc_lo, soc_hi) = if soc_y_min.is_finite() && soc_y_max.is_finite() {
                        let lo = (soc_y_min - 2.0).floor().max(15.0);
                        let hi = (soc_y_max + 2.0).ceil().max(lo + 8.0);
                        (lo, hi)
                    } else {
                        (30.0, 55.0)
                    };

                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("SOC · NPU · DDR · MODEM · SKIN · BATTERY").color(p.text_muted).strong().size(11.0));
                        ui.add_space(8.0);
                        for (lbl, val, col) in [
                            ("Skin", sk_pick, p.series_a),
                            ("Batt", bt_pick, p.series_b),
                            ("NPU", npu_pick, p.series_c),
                            ("DDR", extra_pick("DDR"), p.series_d),
                            ("Modem", extra_pick("Modem"), p.series_e),
                            ("Video", extra_pick("Video"), p.series_f),
                            ("Cam", extra_pick("Cam"), p.series_d),
                        ] {
                            let t = val.map(|v| format!("● {} {:>4.1}C", lbl, v)).unwrap_or_else(|| format!("● {} --.-C", lbl));
                            ui.label(RichText::new(t).monospace().color(col).size(11.5));
                        }
                    });
                    ui.add_space(4.0);
                    Plot::new("soc_extras_plot")
                        .height(175.0)
                        .include_x(-win_f)
                        .include_x(0.0)
                        .include_y(soc_lo)
                        .include_y(soc_hi)
                        .show_grid(false)
                        .show_x(false)
                        .show_y(false)
                        .x_axis_formatter(move |mark, _range| {
                            if mark.value <= x_edge_guard {
                                String::new()
                            } else {
                                format!("{:.0}s", mark.value)
                            }
                        })
                        .y_axis_formatter(|mark, _range| format!("{:.0}C", mark.value))
                        .label_formatter(|name, val| {
                            if name.is_empty() { String::new() } else { format!("{}: {:.1}C", name, val.y) }
                        })
                        .allow_drag(false)
                        .allow_zoom(false)
                        .allow_scroll(false)
                        .allow_boxed_zoom(false)
                        .allow_double_click_reset(false)
                        .set_margin_fraction(Vec2::new(0.0, 0.04))
                        .show(ui, |plot_ui| {
                            let npu_pts: PlotPoints = slice
                                .iter()
                                .filter_map(|s| s.npu_temps.values().copied().reduce(f32::max).map(|t| [s.timestamp - latest_t, t as f64]))
                                .collect();
                            let ddr_pts: PlotPoints = slice
                                .iter()
                                .filter_map(|s| s.extra_temps.get("DDR").map(|&t| [s.timestamp - latest_t, t as f64]))
                                .collect();
                            let mdm_pts: PlotPoints = slice
                                .iter()
                                .filter_map(|s| s.extra_temps.get("Modem").map(|&t| [s.timestamp - latest_t, t as f64]))
                                .collect();
                            let vid_pts: PlotPoints = slice
                                .iter()
                                .filter_map(|s| s.extra_temps.get("Video").map(|&t| [s.timestamp - latest_t, t as f64]))
                                .collect();
                            let cam_pts: PlotPoints = slice
                                .iter()
                                .filter_map(|s| s.extra_temps.get("Cam").map(|&t| [s.timestamp - latest_t, t as f64]))
                                .collect();
                            let sk_pts: PlotPoints = slice
                                .iter()
                                .filter_map(|s| s.skin_temp_c.map(|t| [s.timestamp - latest_t, t as f64]))
                                .collect();
                            let bt_pts: PlotPoints = slice
                                .iter()
                                .filter_map(|s| s.battery_temp_c.map(|t| [s.timestamp - latest_t, t as f64]))
                                .collect();

                            plot_ui.line(Line::new(sk_pts).name("Skin").color(p.series_a).width(2.0_f32));
                            plot_ui.line(Line::new(bt_pts).name("Batt").color(p.series_b).width(1.9_f32));
                            plot_ui.line(Line::new(npu_pts).name("NPU").color(p.series_c).width(1.8_f32));
                            plot_ui.line(Line::new(ddr_pts).name("DDR").color(p.series_d).width(1.7_f32));
                            plot_ui.line(Line::new(mdm_pts).name("Modem").color(p.series_e).width(1.7_f32));
                            plot_ui.line(Line::new(vid_pts).name("Video").color(p.series_f).width(1.6_f32));
                            plot_ui.line(Line::new(cam_pts).name("Cam").color(p.series_d).width(1.6_f32));
                        });
                    ui.add_space(10.0);
                });
            }

            SensorViewMode::ThermalMap => {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    let mut cpu_core_zones: Vec<(String, MetricAgg)> = Vec::new();
                    for (i, core) in self.core_agg.iter().enumerate() {
                        if core.temp.count > 0 {
                            cpu_core_zones.push((format!("CPU{}", i), core.temp));
                        }
                    }
                    let cpu_cluster_zones: Vec<(String, MetricAgg)> = self
                        .cpu_cluster_agg
                        .iter()
                        .filter(|(_, a)| a.count > 0)
                        .map(|(k, a)| (k.clone(), *a))
                        .collect();
                    let gpu_zones: Vec<(String, MetricAgg)> = self
                        .gpu_agg
                        .iter()
                        .filter(|(_, a)| a.count > 0)
                        .map(|(k, a)| (k.clone(), *a))
                        .collect();
                    let npu_zones: Vec<(String, MetricAgg)> = self
                        .npu_agg
                        .iter()
                        .filter(|(_, a)| a.count > 0)
                        .map(|(k, a)| (k.clone(), *a))
                        .collect();
                    let soc_zones: Vec<(String, MetricAgg)> = self
                        .extra_agg
                        .iter()
                        .filter(|(_, a)| a.count > 0)
                        .map(|(k, a)| (k.clone(), *a))
                        .collect();
                    let mut ext_zones: Vec<(String, MetricAgg)> = Vec::new();
                    if skin_agg.count > 0 {
                        ext_zones.push(("Chassis / Skin".into(), skin_agg));
                    }
                    if batt_agg.count > 0 {
                        ext_zones.push(("Battery Cell".into(), batt_agg));
                    }

                    let all_iter = cpu_core_zones
                        .iter()
                        .chain(cpu_cluster_zones.iter())
                        .chain(gpu_zones.iter())
                        .chain(npu_zones.iter())
                        .chain(soc_zones.iter())
                        .chain(ext_zones.iter());

                    let hottest = all_iter
                        .max_by(|a, b| {
                            a.1.pick(mmode)
                                .partial_cmp(&b.1.pick(mmode))
                                .unwrap_or(std::cmp::Ordering::Equal)
                        })
                        .map(|(n, a)| (n.as_str(), a.pick(mmode)));
                    let (diag_title, diag_col) = match hottest {
                        Some((n, t)) if t >= 75.0 => (format!("THROTTLING RISK: {} at {:.1} C", n, t), DANGER),
                        Some((n, t)) if t >= 60.0 => (format!("ELEVATED LOAD: Hottest {} at {:.1} C (Headroom {:.0} C)", n, t, (85.0 - t).max(0.0)), WARNING),
                        Some((n, t)) => (format!("NORMAL THERMAL MARGIN: Hottest {} at {:.1} C", n, t), SUCCESS),
                        None => ("Start Monitor to read thermal sensors.".into(), p.text_muted),
                    };
                    ui.label(RichText::new(diag_title).color(diag_col).strong().size(13.0));
                    ui.add_space(10.0);

                    let draw_group = |ui: &mut egui::Ui,
                                      id: &str,
                                      title: &str,
                                      badge: Option<SensorSource>,
                                      rows: &[(String, MetricAgg)],
                                      bw: f32| {
                        if rows.is_empty() {
                            return;
                        }
                        egui::Frame::NONE
                            .fill(p.bg_card)
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(egui::Margin::same(12))
                            .show(ui, |ui| {
                                ui.set_min_width((ui.available_width() - 2.0).max(200.0));
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(title).color(p.text_muted).strong().size(10.5));
                                    if let Some(src) = badge {
                                        src_badge(ui, src);
                                    }
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        let peak_grp = rows.iter().map(|(_, a)| a.pick(mmode)).fold(0.0f32, f32::max);
                                        ui.label(
                                            RichText::new(format!("Max {:>4.1}C", peak_grp))
                                                .monospace()
                                                .color(semantic_temp_text(p, peak_grp))
                                                .size(10.5),
                                        );
                                    });
                                });
                                ui.add_space(6.0);
                                egui::Grid::new(id).striped(true).num_columns(5).spacing([10.0, 5.5]).show(ui, |ui| {
                                    Self::fixed_cell(ui, 110.0, RichText::new("Sensor").color(p.text_muted).size(10.5).strong(), egui::Align::Min);
                                    Self::fixed_cell(ui, bw, RichText::new("Thermal Level").color(p.text_muted).size(10.5).strong(), egui::Align::Min);
                                    Self::fixed_cell(ui, 54.0, RichText::new("Cur").color(p.text_muted).size(10.5).strong(), egui::Align::Max);
                                    Self::fixed_cell(ui, 54.0, RichText::new("Avg").color(p.text_muted).size(10.5).strong(), egui::Align::Max);
                                    Self::fixed_cell(ui, 54.0, RichText::new("Peak").color(p.text_muted).size(10.5).strong(), egui::Align::Max);
                                    ui.end_row();
                                    for (name, agg) in rows {
                                        let v = agg.pick(mmode);
                                        let bar_col = semantic_temp_bar(v);
                                        Self::fixed_cell(ui, 110.0, RichText::new(name).monospace().color(p.text_primary).strong().size(12.0), egui::Align::Min);
                                        ui.add(
                                            egui::ProgressBar::new((v / 100.0).clamp(0.0, 1.0))
                                                .desired_width(bw)
                                                .desired_height(9.0)
                                                .fill(bar_col),
                                        );
                                        Self::fixed_cell(ui, 54.0, RichText::new(format!("{:>5.1}C", agg.cur)).monospace().color(semantic_temp_text(p, agg.cur)).strong().size(12.0), egui::Align::Max);
                                        Self::fixed_cell(ui, 54.0, RichText::new(format!("{:>5.1}C", agg.avg())).monospace().color(p.text_secondary).size(11.5), egui::Align::Max);
                                        Self::fixed_cell(ui, 54.0, RichText::new(format!("{:>5.1}C", agg.max)).monospace().color(semantic_temp_text(p, agg.max)).strong().size(11.5), egui::Align::Max);
                                        ui.end_row();
                                    }
                                });
                            });
                        ui.add_space(10.0);
                    };

                    let has_any = !cpu_core_zones.is_empty()
                        || !cpu_cluster_zones.is_empty()
                        || !gpu_zones.is_empty()
                        || !npu_zones.is_empty()
                        || !soc_zones.is_empty()
                        || !ext_zones.is_empty();

                    if has_any {
                        let two_col = ui.available_width() >= 980.0;
                        if two_col {
                            let col_w = (ui.available_width() / 2.0 - 360.0).clamp(90.0, 290.0);
                            ui.scope(|ui| {
                                ui.spacing_mut().item_spacing.x = 14.0;
                                ui.columns(2, |cols| {
                                    // Left column: Compute (CPU Cores -> CPU Clusters -> GPU Zones)
                                    draw_group(&mut cols[0], "tmap_cpu_cores", "CPU CORES", Some(cpu_src), &cpu_core_zones, col_w);
                                    draw_group(&mut cols[0], "tmap_cpu_clusters", "CPU CLUSTERS", None, &cpu_cluster_zones, col_w);
                                    draw_group(&mut cols[0], "tmap_gpu_zones", "GPU ZONES", Some(gpu_src), &gpu_zones, col_w);

                                    // Right column: Accelerators, Subsystems & External (NPU -> SoC -> Chassis & Battery)
                                    draw_group(&mut cols[1], "tmap_npu_zones", "NPU / AI ACCELERATOR", None, &npu_zones, col_w);
                                    draw_group(&mut cols[1], "tmap_soc_zones", "SOC SUBSYSTEMS", None, &soc_zones, col_w);
                                    draw_group(&mut cols[1], "tmap_ext_zones", "CHASSIS & BATTERY", None, &ext_zones, col_w);
                                });
                            });
                        } else {
                            let bar_w = (ui.available_width() - 360.0).clamp(110.0, 460.0);
                            draw_group(ui, "tmap_cpu_cores", "CPU CORES", Some(cpu_src), &cpu_core_zones, bar_w);
                            draw_group(ui, "tmap_cpu_clusters", "CPU CLUSTERS", None, &cpu_cluster_zones, bar_w);
                            draw_group(ui, "tmap_gpu_zones", "GPU ZONES", Some(gpu_src), &gpu_zones, bar_w);
                            draw_group(ui, "tmap_npu_zones", "NPU / AI ACCELERATOR", None, &npu_zones, bar_w);
                            draw_group(ui, "tmap_soc_zones", "SOC SUBSYSTEMS", None, &soc_zones, bar_w);
                            draw_group(ui, "tmap_ext_zones", "CHASSIS & BATTERY", None, &ext_zones, bar_w);
                        }
                    }
                });
            }

            SensorViewMode::Grid => {
                // Disciplined Monochromatic 2-Column Telemetry Grid
                let show_all = mmode == SensorMetricMode::All;
                let mode_hdr = match mmode {
                    SensorMetricMode::Live => "Live",
                    SensorMetricMode::Avg => "Avg",
                    SensorMetricMode::Peak => "Peak",
                    SensorMetricMode::All => "Cur / Avg / Peak",
                };

                let render_left = |ui: &mut egui::Ui,
                                   latest: &Option<PerfSample>,
                                   core_agg: &[CoreAgg; 8],
                                   cpu_cluster_agg: &BTreeMap<String, MetricAgg>| {
                    let avail = (ui.available_width() - 8.0).max(400.0);
                    let w_core = (avail * 0.105).clamp(46.0, 58.0);
                    let w_load = (avail * 0.105).clamp(48.0, 60.0);
                    let w_bar = (avail * 0.21).clamp(88.0, 128.0);
                    let w_clk = (avail * 0.22).clamp(96.0, 120.0);
                    let w_tmp = (avail * 0.34).clamp(154.0, 184.0);
                    let tbl_w = w_core + w_load + w_bar + w_clk + w_tmp + 56.0;

                    ui.horizontal(|ui| {
                        ui.label(RichText::new("CPU PER-CORE TELEMETRY (CPU0 - CPU7)").color(p.text_muted).strong().size(11.0));
                        src_badge(ui, cpu_src);
                    });
                    ui.add_space(8.0);
                    egui::Grid::new("cpu_cores_grid").striped(true).num_columns(5).spacing([14.0, 8.5]).show(ui, |ui| {
                        Self::fixed_cell(ui, w_core, RichText::new("Core").color(p.text_muted).size(11.0).strong(), egui::Align::Min);
                        Self::fixed_cell(ui, w_load, RichText::new("Load").color(p.text_muted).size(11.0).strong(), egui::Align::Max);
                        Self::fixed_cell(ui, w_bar, RichText::new("Utilization").color(p.text_muted).size(11.0).strong(), egui::Align::Min);
                        Self::fixed_cell(ui, w_clk, RichText::new("Clock (MHz)").color(p.text_muted).size(11.0).strong(), egui::Align::Max);
                        Self::fixed_cell(ui, w_tmp, RichText::new(mode_hdr).color(p.text_muted).size(11.0).strong(), egui::Align::Max);
                        ui.end_row();
                        for (i, &ca) in core_agg.iter().enumerate() {
                            let c = latest.as_ref().and_then(|s| s.cores.get(i));
                            let load = if ca.load.count > 0 { ca.load.pick(mmode) } else { 0.0 };
                            let cur_m = if ca.mhz.count > 0 { ca.mhz.pick(mmode) as u32 } else { 0 };
                            let max_m = c.map(|x| x.max_mhz).unwrap_or(0);
                            Self::fixed_cell(ui, w_core, RichText::new(format!("CPU{}", i)).monospace().color(p.text_primary).strong().size(12.5), egui::Align::Min);
                            Self::fixed_cell(ui, w_load, RichText::new(format!("{:>3.0}%", load)).monospace().color(p.text_primary).size(12.5), egui::Align::Max);
                            ui.add(
                                egui::ProgressBar::new(load / 100.0)
                                    .desired_width(w_bar)
                                    .desired_height(9.0)
                                    .fill(semantic_load_bar(p, load)),
                            );
                            Self::fixed_cell(ui, w_clk, RichText::new(format!("{:>4}/{:<4}", cur_m, max_m)).monospace().color(p.text_secondary).size(12.0), egui::Align::Max);
                            let (t_str, t_col) = if ca.temp.count > 0 {
                                let tv = ca.temp.pick(mmode);
                                let s = if show_all {
                                    format!("{:>4.1} / {:>4.1} / {:>3.0}C", ca.temp.cur, ca.temp.avg(), ca.temp.max)
                                } else {
                                    format!("{:>5.1} C", tv)
                                };
                                (s, semantic_temp_text(p, tv))
                            } else if show_all {
                                ("--.- / --.- / --C".into(), p.text_muted)
                            } else {
                                (" --.- C".into(), p.text_muted)
                            };
                            Self::fixed_cell(ui, w_tmp, RichText::new(t_str).monospace().color(t_col).strong().size(12.0), egui::Align::Max);
                            ui.end_row();
                        }
                    });

                    if !cpu_cluster_agg.is_empty() && cpu_src == SensorSource::ClusterZone {
                        ui.add_space(10.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("CPU Cluster Sensors (no per-core HAL):").color(p.text_muted).size(11.0));
                            for (k, a) in cpu_cluster_agg {
                                ui.label(
                                    RichText::new(format!("{} {:.1}C", k, a.pick(mmode)))
                                        .monospace()
                                        .color(semantic_temp_text(p, a.pick(mmode)))
                                        .strong()
                                        .size(11.5),
                                );
                            }
                        });
                    }

                    ui.add_space(18.0);
                    Self::hairline(p, ui);
                    ui.add_space(14.0);

                    ui.label(RichText::new("MEMORY, CACHE & ZRAM BREAKDOWN").color(p.text_muted).strong().size(11.0));
                    ui.add_space(8.0);
                    if let Some(ref s) = latest {
                        let m = &s.memory;
                        let pct = if m.total_mb > 0.0 { m.used_mb / m.total_mb } else { 0.0 };
                        let w_ml = (avail * 0.46).clamp(185.0, 235.0);
                        let w_mv = (avail * 0.50).clamp(215.0, 265.0);
                        egui::Grid::new("mem_grid").striped(true).num_columns(2).spacing([20.0, 8.5]).show(ui, |ui| {
                            let rows: [(&str, String, bool); 6] = [
                                ("RAM Used / Total", format!("{:>5.2} / {:.2} GB ({:>2.0}%)", m.used_mb / 1024.0, m.total_mb / 1024.0, pct * 100.0), true),
                                ("Available / Free", format!("{:>5.2} GB (Free {:>4.0} MB)", m.available_mb / 1024.0, m.free_mb), false),
                                ("Page Cache / Buffers", format!("{:>5.2} GB (Buf {:>4.0} MB)", m.cached_mb / 1024.0, m.buffers_mb), false),
                                ("ZRAM Swap Used / Total", format!("{:>5.2} / {:.2} GB", m.swap_used_mb / 1024.0, m.swap_total_mb / 1024.0), false),
                                ("Game Total PSS (All Procs)", s.app_ram_mb.map(|v| format!("{:>6.1} MB", v)).unwrap_or_else(|| "  --.- MB".into()), true),
                                ("GPU Memory (VRAM)", s.gpu_vram_mb.map(|v| format!("{:>6.1} MB", v)).unwrap_or_else(|| "  --.- MB".into()), true),
                            ];
                            for (lbl, val, bold) in rows {
                                Self::fixed_cell(ui, w_ml, RichText::new(lbl).color(p.text_secondary).size(12.0), egui::Align::Min);
                                let mut rt = RichText::new(val).monospace().color(p.text_primary).size(12.5);
                                if bold {
                                    rt = rt.strong();
                                }
                                Self::fixed_cell(ui, w_mv, rt, egui::Align::Max);
                                ui.end_row();
                            }
                        });
                        ui.add_space(10.0);
                        ui.add(
                            egui::ProgressBar::new(pct)
                                .desired_width((tbl_w).min(avail))
                                .desired_height(10.0)
                                .fill(semantic_load_bar(p, pct * 100.0))
                                .show_percentage(),
                        );
                    } else {
                        ui.label(RichText::new("Start Monitor to read memory.").color(p.text_muted).size(12.5));
                    }
                };

                let render_soc_zones = |ui: &mut egui::Ui,
                                        gpu_agg: &BTreeMap<String, MetricAgg>,
                                        npu_agg: &BTreeMap<String, MetricAgg>,
                                        extra_agg: &BTreeMap<String, MetricAgg>| {
                    let avail = (ui.available_width() - 8.0).max(320.0);
                    let w_z = (avail * 0.31).clamp(108.0, 152.0);
                    let w_v = (avail * 0.20).clamp(74.0, 98.0);

                    ui.horizontal(|ui| {
                        ui.label(RichText::new("GPU · NPU · SOC SUBSYSTEM SENSORS").color(p.text_muted).strong().size(11.0));
                        src_badge(ui, gpu_src);
                    });
                    ui.add_space(8.0);
                    egui::Grid::new("soc_zones_grid").striped(true).num_columns(4).spacing([16.0, 7.5]).show(ui, |ui| {
                        Self::fixed_cell(ui, w_z, RichText::new("Zone").color(p.text_muted).size(11.0).strong(), egui::Align::Min);
                        Self::fixed_cell(ui, w_v, RichText::new("Current").color(p.text_muted).size(11.0).strong(), egui::Align::Max);
                        Self::fixed_cell(ui, w_v, RichText::new("Avg").color(p.text_muted).size(11.0).strong(), egui::Align::Max);
                        Self::fixed_cell(ui, w_v, RichText::new("Peak").color(p.text_muted).size(11.0).strong(), egui::Align::Max);
                        ui.end_row();
                        let mut any_row = false;
                        for (grp_title, map) in [
                            ("GPU ZONES", gpu_agg),
                            ("NPU / AI", npu_agg),
                            ("SOC SUBSYSTEMS", extra_agg),
                        ] {
                            if map.is_empty() {
                                continue;
                            }
                            any_row = true;
                            Self::fixed_cell(ui, w_z, RichText::new(grp_title).color(p.text_muted).strong().size(10.0), egui::Align::Min);
                            Self::fixed_cell(ui, w_v, RichText::new("").size(10.0), egui::Align::Max);
                            Self::fixed_cell(ui, w_v, RichText::new("").size(10.0), egui::Align::Max);
                            Self::fixed_cell(ui, w_v, RichText::new("").size(10.0), egui::Align::Max);
                            ui.end_row();
                            for (k, a) in map {
                                Self::fixed_cell(ui, w_z, RichText::new(k).monospace().color(p.text_secondary).strong().size(12.5), egui::Align::Min);
                                Self::fixed_cell(ui, w_v, RichText::new(format!("{:>5.1} C", a.cur)).monospace().color(semantic_temp_text(p, a.cur)).strong().size(12.5), egui::Align::Max);
                                Self::fixed_cell(ui, w_v, RichText::new(format!("{:>5.1} C", a.avg())).monospace().color(p.text_secondary).size(12.0), egui::Align::Max);
                                Self::fixed_cell(ui, w_v, RichText::new(format!("{:>5.1} C", a.max)).monospace().color(semantic_temp_text(p, a.max)).strong().size(12.0), egui::Align::Max);
                                ui.end_row();
                            }
                        }
                        if !any_row {
                            for name in ["GPU0", "GPU1", "GPU2", "DDR / Modem"] {
                                Self::fixed_cell(ui, w_z, RichText::new(name).monospace().color(p.text_muted).size(12.5), egui::Align::Min);
                                Self::fixed_cell(ui, w_v, RichText::new(" --.- C").monospace().color(p.text_muted).size(12.5), egui::Align::Max);
                                Self::fixed_cell(ui, w_v, RichText::new(" --.- C").monospace().color(p.text_muted).size(12.5), egui::Align::Max);
                                Self::fixed_cell(ui, w_v, RichText::new(" --.- C").monospace().color(p.text_muted).size(12.5), egui::Align::Max);
                                ui.end_row();
                            }
                        }
                    });
                };

                let render_power_and_meta = |ui: &mut egui::Ui,
                                             latest: &Option<PerfSample>,
                                             sensor_agg: &HashMap<String, MetricAgg>| {
                    let avail = (ui.available_width() - 8.0).max(380.0);
                    let w_lbl = (avail * 0.31).clamp(138.0, 174.0);
                    let w_cur = (avail * 0.175).clamp(78.0, 98.0);
                    let w_avg = (avail * 0.175).clamp(78.0, 98.0);
                    let w_mm = (avail * 0.30).clamp(136.0, 172.0);

                    ui.horizontal(|ui| {
                        ui.label(RichText::new("BATTERY POWER & THERMALS").color(p.text_muted).strong().size(11.0));
                        src_badge(ui, pwr_src);
                        if chg_st != ChargingState::Unknown {
                            let c_col = if chg_st.is_external_power() { WARNING } else { SUCCESS };
                            ui.label(RichText::new(chg_st.label()).monospace().color(c_col).size(10.5).strong());
                        }
                    });
                    ui.add_space(8.0);
                    egui::Grid::new("pwr_grid").striped(true).num_columns(4).spacing([14.0, 8.0]).show(ui, |ui| {
                        Self::fixed_cell(ui, w_lbl, RichText::new("Sensor").color(p.text_muted).size(11.0).strong(), egui::Align::Min);
                        Self::fixed_cell(ui, w_cur, RichText::new("Current").color(p.text_muted).size(11.0).strong(), egui::Align::Max);
                        Self::fixed_cell(ui, w_avg, RichText::new("Avg").color(p.text_muted).size(11.0).strong(), egui::Align::Max);
                        Self::fixed_cell(ui, w_mm, RichText::new("Min / Peak").color(p.text_muted).size(11.0).strong(), egui::Align::Max);
                        ui.end_row();
                        let rows: [(&str, &str, &str, bool); 7] = [
                            ("power_w", "Battery Power", "W", false),
                            ("current_ma", "Battery Current", "mA", false),
                            ("voltage_v", "Battery Voltage", "V", false),
                            ("skin_temp", "Chassis / Skin Temp", "C", true),
                            ("batt_temp", "Battery Temp (Live)", "C", true),
                            ("cpu_peak", "CPU Hottest Zone", "C", true),
                            ("gpu_peak", "GPU Hottest Zone", "C", true),
                        ];
                        for (k, label, unit, is_temp) in rows {
                            let agg = sensor_agg.get(k).copied();
                            Self::fixed_cell(ui, w_lbl, RichText::new(label).color(p.text_secondary).size(12.0), egui::Align::Min);
                            match agg {
                                Some(a) if a.count > 0 => {
                                    let val_disp = a.pick(mmode);
                                    let col = if is_temp { semantic_temp_text(p, val_disp) } else { p.text_primary };
                                    let fmt_v = |v: f32| {
                                        if unit == "V" {
                                            format!("{:>5.3} V", v)
                                        } else if unit == "W" {
                                            format!("{:>5.2} W", v)
                                        } else if unit == "mA" {
                                            format!("{:>4.0} mA", v)
                                        } else {
                                            format!("{:>5.1} C", v)
                                        }
                                    };
                                    Self::fixed_cell(ui, w_cur, RichText::new(fmt_v(val_disp)).monospace().color(col).strong().size(12.5), egui::Align::Max);
                                    Self::fixed_cell(ui, w_avg, RichText::new(fmt_v(a.avg())).monospace().color(p.text_secondary).size(12.0), egui::Align::Max);
                                    Self::fixed_cell(ui, w_mm, RichText::new(format!("{} / {}", fmt_v(a.min).trim(), fmt_v(a.max).trim())).monospace().color(p.text_muted).size(11.5), egui::Align::Max);
                                }
                                _ => {
                                    Self::fixed_cell(ui, w_cur, RichText::new("--").monospace().color(p.text_muted).size(12.5), egui::Align::Max);
                                    Self::fixed_cell(ui, w_avg, RichText::new("--").monospace().color(p.text_muted).size(12.0), egui::Align::Max);
                                    Self::fixed_cell(ui, w_mm, RichText::new("-- / --").monospace().color(p.text_muted).size(11.5), egui::Align::Max);
                                }
                            }
                            ui.end_row();
                        }
                    });

                    ui.add_space(18.0);
                    Self::hairline(p, ui);
                    ui.add_space(12.0);

                    ui.label(RichText::new("SENSOR PROVENANCE & SURFACE").color(p.text_muted).strong().size(11.0));
                    ui.add_space(8.0);
                    let gpu_load_src = if latest.as_ref().and_then(|s| s.gpu_util_pct).is_some() {
                        SensorSource::SysfsDirect
                    } else {
                        SensorSource::Unavailable
                    };
                    egui::Grid::new("prov_grid").striped(true).num_columns(2).spacing([16.0, 7.5]).show(ui, |ui| {
                        for (lbl, src) in [
                            ("CPU Thermal Zones", cpu_src),
                            ("GPU Thermal Zones", gpu_src),
                            ("Battery Fuel Gauge", pwr_src),
                            ("GPU Utilization (sysfs)", gpu_load_src),
                        ] {
                            Self::fixed_cell(ui, 178.0, RichText::new(lbl).color(p.text_secondary).size(12.0), egui::Align::Min);
                            ui.horizontal(|ui| {
                                src_badge(ui, src);
                                ui.add_space(4.0);
                                ui.label(RichText::new(src.label()).color(p.text_muted).size(11.5));
                            });
                            ui.end_row();
                        }
                    });
                    if let Some(ref s) = latest {
                        if !s.active_layer.is_empty() {
                            ui.add_space(10.0);
                            ui.add(egui::Label::new(RichText::new(format!("SurfaceFlinger: {}", s.active_layer)).monospace().color(p.text_muted).size(11.0)).truncate());
                        }
                    }
                };

                let ultra_wide = ui.available_width() >= 1220.0;
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    if ultra_wide {
                        ui.scope(|ui| {
                            ui.spacing_mut().item_spacing.x = 24.0;
                            ui.columns(3, |cols| {
                                render_left(&mut cols[0], &latest, &self.core_agg, &self.cpu_cluster_agg);
                                render_soc_zones(&mut cols[1], &self.gpu_agg, &self.npu_agg, &self.extra_agg);
                                render_power_and_meta(&mut cols[2], &latest, &self.sensor_agg);
                            });
                        });
                    } else if wide {
                        ui.scope(|ui| {
                            ui.spacing_mut().item_spacing.x = 22.0;
                            ui.columns(2, |cols| {
                                render_left(&mut cols[0], &latest, &self.core_agg, &self.cpu_cluster_agg);
                                render_soc_zones(&mut cols[1], &self.gpu_agg, &self.npu_agg, &self.extra_agg);
                                cols[1].add_space(18.0);
                                Self::hairline(p, &mut cols[1]);
                                cols[1].add_space(14.0);
                                render_power_and_meta(&mut cols[1], &latest, &self.sensor_agg);
                            });
                        });
                    } else {
                        render_left(ui, &latest, &self.core_agg, &self.cpu_cluster_agg);
                        ui.add_space(18.0);
                        Self::hairline(p, ui);
                        ui.add_space(14.0);
                        render_soc_zones(ui, &self.gpu_agg, &self.npu_agg, &self.extra_agg);
                        ui.add_space(18.0);
                        Self::hairline(p, ui);
                        ui.add_space(14.0);
                        render_power_and_meta(ui, &latest, &self.sensor_agg);
                    }
                });
            }
        }
    }

    fn ui_tweaks(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        let is_hyperos = self.adb.serial.is_none() || self.device_info.is_hyperos;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Tweaks & Gaming").color(p.text_primary).size(21.0).strong());
            if self.adb.serial.is_some() && !is_hyperos {
                ui.label(
                    RichText::new("Universal Android mode (HyperOS-only tweaks skipped)")
                        .color(p.text_muted)
                        .size(11.0),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for pr in PRESETS.iter().rev() {
                    if ui.add(Self::subtle_button(p, pr.name)).clicked() {
                        for t in TWEAKS {
                            let allowed = !t.hyperos_only || is_hyperos;
                            self.tweak_checked.insert(t.id.to_string(), allowed && pr.tweaks.contains(&t.id));
                        }
                        self.status_text = format!("Loaded preset '{}'", pr.name);
                    }
                }
            });
        });
        ui.add_space(10.0);
        Self::hairline(p, ui);

        egui::ScrollArea::vertical().max_height(ui.available_height() - 52.0).show(ui, |ui| {
            for cat in ["Display & UI", "Gaming & Performance", "Privacy & Telemetry", "Experimental & Advanced"] {
                let is_exp = cat == "Experimental & Advanced";
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(cat.to_uppercase())
                            .color(if is_exp { DANGER } else { self.accent() })
                            .strong()
                            .size(10.5),
                    );
                    if is_exp {
                        ui.label(RichText::new("REVERSIBLE").color(WARNING).size(10.0).strong());
                    }
                });
                ui.add_space(4.0);
                for t in TWEAKS.iter().filter(|x| x.category == cat) {
                    ui.add_space(4.0);
                    let eff_hz = self.effective_target_hz();
                    let label_text = if t.id == "refresh_lock" {
                        format!("{} ({}Hz)", t.name, eff_hz)
                    } else {
                        t.name.to_string()
                    };
                    let mut checked = *self.tweak_checked.get(t.id).unwrap_or(&t.default_enabled);
                    let enabled_for_oem = !t.hyperos_only || is_hyperos;
                    ui.horizontal_wrapped(|ui| {
                        ui.add_enabled_ui(enabled_for_oem, |ui| {
                            if ui.checkbox(&mut checked, RichText::new(label_text).color(p.text_primary).strong().size(13.0)).changed() {
                                self.tweak_checked.insert(t.id.to_string(), checked);
                            }
                        });
                        if t.id == "refresh_lock" {
                            ui.add_space(8.0);
                            for (lbl, hz) in [("Auto", 0u32), ("60Hz", 60), ("90Hz", 90), ("120Hz", 120), ("144Hz", 144)] {
                                let sel = self.cfg.target_refresh_hz == hz;
                                let txt = if hz == 0 && self.device_info.max_refresh_hz > 0 {
                                    format!("Auto ({}Hz)", self.device_info.max_refresh_hz)
                                } else {
                                    lbl.to_string()
                                };
                                if ui.add(self.segmented_btn(p, &txt, sel)).clicked() {
                                    self.cfg.target_refresh_hz = hz;
                                    let _ = self.cfg.save();
                                }
                            }
                        }
                        if t.hyperos_only {
                            ui.label(RichText::new("HYPEROS").monospace().color(POCO_YELLOW).size(9.5).strong());
                        }
                        if t.experimental {
                            ui.label(RichText::new("EXPERIMENTAL").color(DANGER).size(9.5).strong());
                        }
                    });
                    ui.indent(t.id, |ui| {
                        ui.label(RichText::new(t.description).color(p.text_secondary).size(11.5));
                    });
                    ui.add_space(6.0);
                    Self::hairline(p, ui);
                }
            }

            // Per-Game Android Game Mode & Resolution Downscaler
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("GAME OVERRIDE").color(DANGER).strong().size(10.5));
                ui.label(RichText::new("EXPERIMENTAL").color(WARNING).size(10.0).strong());
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Package:").color(p.text_secondary).size(11.5));
                ui.add(egui::TextEdit::singleline(&mut self.game_pkg).desired_width(200.0).hint_text("com.mobile.legends"));
                ui.add_space(6.0);
                for m in ["performance", "standard", "battery"] {
                    let act = self.game_mode == m;
                    if ui.add(self.segmented_btn(p, m, act)).clicked() {
                        self.game_mode = m.to_string();
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Scale:").color(p.text_secondary).size(11.5));
                for sc in ["1.0", "0.9", "0.85", "0.75", "0.65"] {
                    let act = self.game_downscale == sc;
                    if ui.add(self.segmented_btn(p, &format!("{}x", sc), act)).clicked() {
                        self.game_downscale = sc.to_string();
                    }
                }
                ui.add_space(8.0);
                ui.label(RichText::new("FPS:").color(p.text_secondary).size(11.5));
                for fps in ["120", "90", "60"] {
                    let act = self.game_fps == fps;
                    if ui.add(self.segmented_btn(p, fps, act)).clicked() {
                        self.game_fps = fps.to_string();
                    }
                }
                ui.add_space(8.0);
                let pkg = self.game_pkg.trim().to_string();
                let can = !self.busy && self.adb.serial.is_some() && !pkg.is_empty();
                if ui.add_enabled(can, self.accent_button("Apply Override")).clicked() {
                    let mode_num = match self.game_mode.as_str() {
                        "performance" => "2",
                        "battery" => "3",
                        _ => "1",
                    };
                    let overlay = format!(
                        "mode={},downscaleFactor={},fps={}",
                        mode_num, self.game_downscale, self.game_fps
                    );
                    let steps = vec![
                        (format!("Set game mode {} ({})", self.game_mode, pkg), vec!["shell".into(), "cmd".into(), "game".into(), "mode".into(), self.game_mode.clone(), pkg.clone()]),
                        (format!("Set game_overlay ({})", overlay), vec!["shell".into(), "device_config".into(), "put".into(), "game_overlay".into(), pkg.clone(), overlay]),
                    ];
                    self.run_batch(steps, format!("Game Override ({})", pkg), false);
                }
                if ui.add_enabled(can, Self::subtle_button(p, "Reset")).clicked() {
                    let steps = vec![
                        (format!("Reset game mode ({})", pkg), vec!["shell".into(), "cmd".into(), "game".into(), "mode".into(), "standard".into(), pkg.clone()]),
                        (format!("Clear game overlay ({})", pkg), vec!["shell".into(), "device_config".into(), "delete".into(), "game_overlay".into(), pkg.clone()]),
                    ];
                    self.run_batch(steps, format!("Reset Game Override ({})", pkg), false);
                }
            });

            ui.add_space(14.0);
            Self::hairline(p, ui);
            ui.add_space(12.0);

            // Doze Whitelist (Notifications)
            ui.label(RichText::new("DOZE WHITELIST (NOTIFICATIONS)").color(self.accent()).strong().size(10.5));
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                for (lbl, pkg) in [
                    ("WhatsApp", "com.whatsapp"),
                    ("Telegram", "org.telegram.messenger"),
                    ("Discord", "com.discord"),
                    ("Gmail", "com.google.android.gm"),
                ] {
                    if ui.add(Self::subtle_button(p, lbl)).clicked() {
                        self.notif_pkg = pkg.to_string();
                    }
                }
                ui.add(egui::TextEdit::singleline(&mut self.notif_pkg).desired_width(190.0).hint_text("Package name"));
                let pkg = self.notif_pkg.trim().to_string();
                let can = !self.busy && self.adb.serial.is_some() && !pkg.is_empty();
                if ui.add_enabled(can, self.accent_button("Whitelist App")).clicked() {
                    let adb = self.adb.clone();
                    let tx = self.tx.clone();
                    std::thread::spawn(move || {
                        let res = adb.whitelist_doze(&pkg);
                        let _ = tx.send(BgMsg::Log(format!("[Doze Whitelist] {}: {}", pkg, res.combined())));
                        let _ = tx.send(BgMsg::Status(if res.ok { format!("Whitelisted {} for instant notifications.", pkg) } else { "Whitelist failed.".into() }));
                    });
                }
            });
            ui.add_space(10.0);
        });

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui.add_enabled(!self.busy && self.adb.serial.is_some(), self.accent_button("Apply Selected Tweaks")).clicked() {
                let hz = self.effective_target_hz();
                let mut steps = Vec::new();
                for t in TWEAKS {
                    if *self.tweak_checked.get(t.id).unwrap_or(&false) {
                        steps.extend(build_tweak_commands(t, hz, is_hyperos));
                    }
                }
                if !steps.is_empty() {
                    self.run_batch(steps, "Apply Selected Tweaks".into(), true);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(!self.busy && self.adb.serial.is_some(), Self::danger_outline_button("Revert All Defaults")).clicked() {
                    self.confirm_modal = Some((
                        "Revert All Tweaks".into(),
                        "Reset all tweaks back to stock defaults?".into(),
                        ConfirmAction::RevertAll,
                    ));
                }
            });
        });
    }

    fn ui_debloater(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Package Debloater").color(p.text_primary).size(21.0).strong());
            ui.label(RichText::new("Core & HyperOS Protected").color(SUCCESS).size(11.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(!self.busy && self.adb.serial.is_some(), self.accent_button("Scan Installed")).clicked() {
                    self.scan_bloat();
                }
            });
        });
        ui.add_space(8.0);

        ui.horizontal_wrapped(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.bloat_search).desired_width(210.0).hint_text("Search package..."));
            for r in ["All", "Safe", "Optional"] {
                let act = self.bloat_risk_filter == r;
                if ui.add(self.segmented_btn(p, r, act)).clicked() {
                    self.bloat_risk_filter = r.to_string();
                }
            }
            if ui.add(Self::subtle_button(p, "Select Safe")).clicked() {
                for b in CURATED_BLOAT {
                    let st = self.package_states.get(b.package).map(|s| s.as_str()).unwrap_or("");
                    if b.risk == "Safe" && (st.is_empty() || st == "Installed") {
                        self.bloat_checked.insert(b.package.to_string(), true);
                    }
                }
            }
            if ui.add(Self::subtle_button(p, "Clear")).clicked() {
                for v in self.bloat_checked.values_mut() {
                    *v = false;
                }
            }
            if ui.add(Self::subtle_button(p, "Backup List")).clicked() {
                let pkgs: Vec<String> = CURATED_BLOAT
                    .iter()
                    .filter(|b| {
                        *self.bloat_checked.get(b.package).unwrap_or(&false)
                            || matches!(self.package_states.get(b.package).map(|s| s.as_str()), Some("Removed") | Some("Disabled"))
                    })
                    .map(|b| b.package.to_string())
                    .collect();
                let fname = format!("uap_debloat_{}.json", chrono::Local::now().format("%Y%m%d_%H%M%S"));
                let path = self.cfg.snapshots_dir().join(&fname);
                match export_debloat_profile(&self.device_info.model, &pkgs, &path) {
                    Ok(_) => {
                        self.push_log(format!("[OK] Backed up {} packages to {}", pkgs.len(), path.display()));
                        self.status_text = format!("Backed up {} packages ({})", pkgs.len(), fname);
                    }
                    Err(e) => self.push_log(format!("[ERROR] Backup failed: {}", e)),
                }
            }
            if ui.add(Self::subtle_button(p, "Import List")).clicked() {
                if let Some(path) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file() {
                    match import_debloat_profile(&path) {
                        Ok(pkgs) => {
                            for v in self.bloat_checked.values_mut() {
                                *v = false;
                            }
                            for pkg in &pkgs {
                                self.bloat_checked.insert(pkg.clone(), true);
                            }
                            self.push_log(format!("[OK] Imported {} packages from profile.", pkgs.len()));
                            self.status_text = format!("Selected {} packages from profile.", pkgs.len());
                        }
                        Err(e) => self.push_log(format!("[ERROR] Import failed: {}", e)),
                    }
                }
            }
        });
        ui.add_space(8.0);
        Self::hairline(p, ui);

        let q = self.bloat_search.trim().to_lowercase();
        egui::ScrollArea::vertical().max_height(ui.available_height() - 52.0).show(ui, |ui| {
            for b in CURATED_BLOAT {
                if self.bloat_risk_filter != "All" && b.risk != self.bloat_risk_filter {
                    continue;
                }
                if !q.is_empty()
                    && !b.label.to_lowercase().contains(&q)
                    && !b.package.to_lowercase().contains(&q)
                    && !b.description.to_lowercase().contains(&q)
                {
                    continue;
                }
                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    let chk = self.bloat_checked.entry(b.package.to_string()).or_insert(false);
                    ui.checkbox(chk, "");
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(b.label).color(p.text_primary).strong().size(12.5));
                            ui.label(RichText::new(b.package).monospace().color(p.text_muted).size(11.0));
                        });
                        ui.label(RichText::new(b.description).color(p.text_secondary).size(11.0));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let st = self.package_states.get(b.package).map(|s| s.as_str()).unwrap_or("Not Scanned");
                        let st_col = match st {
                            "Installed" => WARNING,
                            "Disabled" => p.text_secondary,
                            "Removed" => SUCCESS,
                            _ => p.text_muted,
                        };
                        ui.label(RichText::new(st).color(st_col).strong().size(11.0));
                        ui.add_space(10.0);
                        let r_col = if b.risk == "Safe" { SUCCESS } else { p.text_muted };
                        ui.label(RichText::new(b.risk.to_uppercase()).color(r_col).size(10.0).strong());
                    });
                });
                ui.add_space(5.0);
                Self::hairline(p, ui);
            }
        });

        ui.add_space(8.0);
        let selected_pkgs: Vec<String> = CURATED_BLOAT
            .iter()
            .filter(|b| *self.bloat_checked.get(b.package).unwrap_or(&false))
            .map(|b| b.package.to_string())
            .collect();
        ui.horizontal(|ui| {
            let can = !self.busy && self.adb.serial.is_some() && !selected_pkgs.is_empty();
            if ui.add_enabled(can, self.accent_button("Disable (Auto-Fallback)")).clicked() {
                self.confirm_modal = Some((
                    "Confirm Disable".into(),
                    format!("Disable {} selected package(s) on {}?", selected_pkgs.len(), self.device_info.model),
                    ConfirmAction::Debloat("disable".into(), selected_pkgs.clone()),
                ));
            }
            if ui.add_enabled(can, Self::danger_outline_button("Uninstall (User 0)")).clicked() {
                self.confirm_modal = Some((
                    "Confirm Uninstall (User 0)".into(),
                    format!("Uninstall {} selected package(s) for user 0?", selected_pkgs.len()),
                    ConfirmAction::Debloat("uninstall".into(), selected_pkgs.clone()),
                ));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(can, Self::subtle_button(p, "Restore Selected")).clicked() {
                    self.confirm_modal = Some((
                        "Confirm Restore".into(),
                        format!("Restore {} selected package(s)?", selected_pkgs.len()),
                        ConfirmAction::Debloat("restore".into(), selected_pkgs.clone()),
                    ));
                }
            });
        });
    }

    fn ui_toolbox(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.label(RichText::new("Toolbox & Wireless ADB").color(p.text_primary).size(21.0).strong());
            ui.add_space(10.0);
            Self::hairline(p, ui);

            // 1-Click Auto Wireless ADB (IPv4 & IPv6)
            ui.add_space(12.0);
            Self::section_label(p, ui, "WIRELESS ADB");
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(!self.busy && self.adb.serial.is_some(), self.accent_button("Auto-Connect Wi-Fi")).clicked() {
                    self.auto_connect_wireless();
                }
                ui.add_space(6.0);
                ui.add(egui::TextEdit::singleline(&mut self.wifi_ip).desired_width(210.0).hint_text("IPv4 or [IPv6]:5555"));
                if ui.add_enabled(!self.busy && !self.wifi_ip.trim().is_empty(), Self::subtle_button(p, "Connect")).clicked() {
                    let adb = self.adb.clone();
                    let ip = self.wifi_ip.clone();
                    let tx = self.tx.clone();
                    std::thread::spawn(move || {
                        let res = adb.connect_wireless(&ip);
                        let _ = tx.send(BgMsg::Log(format!("[Wireless ADB] {}", res.combined())));
                        let _ = tx.send(BgMsg::Status(if res.ok { format!("Connected to {}", ip) } else { "Wireless connect failed.".into() }));
                    });
                }
            });

            ui.add_space(14.0);
            Self::hairline(p, ui);
            ui.add_space(12.0);

            // APK Sideloader & Reboot Controls
            Self::section_label(p, ui, "DEVICE UTILITIES & POWER");
            ui.horizontal_wrapped(|ui| {
                let connected = !self.busy && self.adb.serial.is_some();
                if ui.add_enabled(connected, Self::subtle_button(p, "Install APK...")).clicked() {
                    if let Some(path) = rfd::FileDialog::new().add_filter("Android Package", &["apk"]).pick_file() {
                        let adb = self.adb.clone();
                        let tx = self.tx.clone();
                        std::thread::spawn(move || {
                            let _ = tx.send(BgMsg::Busy(true));
                            let _ = tx.send(BgMsg::Status(format!("Installing {}...", path.file_name().unwrap_or_default().to_string_lossy())));
                            let res = adb.install_apk(&path);
                            let _ = tx.send(BgMsg::Log(format!("[APK Install] {}", res.combined())));
                            let _ = tx.send(BgMsg::Status(if res.ok { "APK installed successfully.".into() } else { "APK install failed.".into() }));
                            let _ = tx.send(BgMsg::Busy(false));
                        });
                    }
                }
                ui.add_space(8.0);
                for (lbl, mode) in [("Reboot System", "system"), ("Reboot Recovery", "recovery"), ("Reboot Fastboot", "bootloader")] {
                    if ui.add_enabled(connected, Self::subtle_button(p, lbl)).clicked() {
                        self.confirm_modal = Some((
                            lbl.into(),
                            format!("{} on {} now?", lbl, self.device_info.model),
                            ConfirmAction::Reboot(mode.into()),
                        ));
                    }
                }
                ui.add_space(8.0);
                if ui.add_enabled(connected, Self::danger_outline_button("Exit Dev Mode (Banking / App Safe)")).clicked() {
                    self.confirm_modal = Some((
                        "Exit Developer Mode".into(),
                        "Turn off Wireless Debugging, USB Debugging, and Developer Options so banking, e-wallet, government, and anti-cheat apps work normally again?\n\nNote: This disconnects UAP. If you used Wireless ADB (TCP/IP 5555), restart your phone once to fully close the port.".into(),
                        ConfirmAction::ExitDevMode,
                    ));
                }
            });

            ui.add_space(14.0);
            Self::hairline(p, ui);
            ui.add_space(12.0);

            // Maintenance Tasks
            Self::section_label(p, ui, "MAINTENANCE");
            for task in MAINTENANCE_TASKS {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(task.name).color(p.text_primary).strong().size(13.0));
                            ui.label(RichText::new(format!("· Est. {}", task.estimated_time)).color(p.text_muted).size(11.0));
                        });
                        ui.label(RichText::new(task.description).color(p.text_secondary).size(11.5));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add_enabled(!self.busy && self.adb.serial.is_some(), Self::outline_button(p, "Run", false)).clicked() {
                            let steps = task
                                .commands
                                .iter()
                                .map(|c| (task.name.to_string(), c.iter().map(|s| s.to_string()).collect()))
                                .collect();
                            self.run_batch(steps, task.name.to_string(), false);
                        }
                    });
                });
                ui.add_space(6.0);
                Self::hairline(p, ui);
            }

            ui.add_space(14.0);

            // Advanced Quick ADB Shell
            Self::section_label(p, ui, "ADB SHELL");
            ui.horizontal(|ui| {
                let enter = ui
                    .add(egui::TextEdit::singleline(&mut self.quick_shell_cmd).desired_width(360.0).hint_text("e.g. getprop ro.mi.os.version.name"))
                    .lost_focus()
                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let can = !self.busy && self.adb.serial.is_some() && !self.quick_shell_cmd.trim().is_empty();
                if (enter && can) || ui.add_enabled(can, Self::subtle_button(p, "Execute")).clicked() {
                    let cmd_str = self.quick_shell_cmd.trim().to_string();
                    let adb = self.adb.clone();
                    let tx = self.tx.clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(BgMsg::Log(format!("[Shell] $ {}", cmd_str)));
                        let res = adb.shell(&[&cmd_str]);
                        let out = res.combined();
                        let _ = tx.send(BgMsg::ShellOutput(if out.is_empty() { "(no output)".into() } else { out.clone() }));
                        let _ = tx.send(BgMsg::Log(format!("  -> {}", out.lines().next().unwrap_or("OK"))));
                    });
                }
            });
            if !self.quick_shell_out.is_empty() {
                ui.add_space(6.0);
                egui::Frame::NONE
                    .fill(p.plot_bg)
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.style_mut().interaction.selectable_labels = true;
                        ui.label(RichText::new(&self.quick_shell_out).monospace().color(p.text_primary).size(11.0));
                    });
            }
            ui.add_space(10.0);
        });
    }

    fn ui_settings(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let p = self.pal();
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.label(RichText::new("Settings").color(p.text_primary).size(21.0).strong());
            ui.add_space(10.0);
            Self::hairline(p, ui);
            ui.add_space(12.0);

            Self::section_label(p, ui, "APPEARANCE & TYPOGRAPHY");
            ui.horizontal(|ui| {
                ui.label(RichText::new("Color Mode").color(p.text_primary).size(12.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for (lbl, is_dark) in [("Light", false), ("Dark", true)] {
                        let sel = self.cfg.dark_mode == is_dark;
                        if ui.add(self.segmented_btn(p, lbl, sel)).clicked() {
                            self.cfg.dark_mode = is_dark;
                            Self::apply_style(ctx, &self.cfg);
                            let _ = self.cfg.save();
                        }
                    }
                });
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("UI & Font Scale").color(p.text_primary).size(12.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for (lbl, val) in [("XL (120%)", 1.20_f32), ("Large (110%)", 1.10), ("Native (100%)", 1.00), ("Compact (90%)", 0.90)] {
                        let sel = (self.cfg.ui_scale - val).abs() < 0.03;
                        if ui.add(self.segmented_btn(p, lbl, sel)).clicked() {
                            self.cfg.ui_scale = val;
                            Self::apply_style(ctx, &self.cfg);
                            let _ = self.cfg.save();
                        }
                    }
                });
            });

            ui.add_space(16.0);
            Self::hairline(p, ui);
            ui.add_space(12.0);

            Self::section_label(p, ui, "LIVE TELEMETRY & SENSORS");
            ui.horizontal(|ui| {
                ui.label(RichText::new("Sampling Interval").color(p.text_primary).size(12.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for (lbl, ms) in [("5s", 5000u64), ("2s", 2000), ("1s", 1000), ("500ms (2Hz)", 500), ("250ms (4Hz)", 250)] {
                        let sel = self.cfg.poll_interval_ms == ms;
                        if ui.add(self.segmented_btn(p, lbl, sel)).clicked() {
                            self.cfg.poll_interval_ms = ms;
                            self.poll_interval_atomic.store(ms, Ordering::Relaxed);
                            let _ = self.cfg.save();
                        }
                    }
                });
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new("Applies live without restarting monitor. 500ms-1s recommended for accurate FPS/Watt; 250ms adds slight ADB CPU load.")
                    .color(p.text_muted)
                    .size(11.0),
            );
            ui.add_space(10.0);
            if ui.checkbox(&mut self.cfg.auto_refresh_on_start, RichText::new("Auto-detect ADB device on startup").color(p.text_primary).size(12.5)).changed() {
                let _ = self.cfg.save();
            }
            ui.add_space(6.0);
            if ui.checkbox(&mut self.cfg.auto_save_on_stop, RichText::new("Auto-save HTML + CSV report automatically when stopping monitor").color(p.text_primary).size(12.5)).changed() {
                let _ = self.cfg.save();
            }

            ui.add_space(16.0);
            Self::hairline(p, ui);
            ui.add_space(12.0);

            Self::section_label(p, ui, "STORAGE & OUTPUT FOLDER");
            ui.label(
                RichText::new("Screenshots, HTML+CSV reports, and snapshots save automatically into this folder (no Save dialog popups).")
                    .color(p.text_muted)
                    .size(11.0),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(egui::TextEdit::singleline(&mut self.cfg.export_dir).desired_width(360.0).hint_text("Documents\\UAP"))
                    .lost_focus()
                {
                    let _ = self.cfg.save();
                }
                if ui.add(Self::subtle_button(p, "Browse Folder...")).clicked() {
                    if let Some(dir) = rfd::FileDialog::new()
                        .set_directory(self.cfg.output_root())
                        .pick_folder()
                    {
                        self.cfg.export_dir = dir.display().to_string();
                        let _ = self.cfg.save();
                        self.status_text = format!("Output folder set to {}", self.cfg.export_dir);
                    }
                }
                if ui.add(Self::subtle_button(p, "Open Folder")).clicked() {
                    Self::open_folder(&self.cfg.output_root());
                }
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new("Subfolders created automatically: reports\\  ·  screenshots\\  ·  snapshots\\")
                    .monospace()
                    .color(p.text_muted)
                    .size(10.5),
            );

            ui.add_space(16.0);
            Self::hairline(p, ui);
            ui.add_space(12.0);

            Self::section_label(p, ui, "ADB ENGINE");
            ui.label(
                RichText::new(format!(
                    "Active Binary: {}",
                    self.adb.adb_path.as_ref().map(|x| x.display().to_string()).unwrap_or_else(|| "Not Found".into())
                ))
                .monospace()
                .color(p.text_secondary)
                .size(11.0),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.cfg.custom_adb_path).desired_width(300.0).hint_text("Leave blank for auto-detect"));
                if ui.add(Self::subtle_button(p, "Browse adb.exe")).clicked() {
                    if let Some(path) = rfd::FileDialog::new().add_filter("ADB", &["exe"]).pick_file() {
                        self.cfg.custom_adb_path = path.display().to_string();
                        self.adb = AdbClient::new(Some(&self.cfg.custom_adb_path));
                        let _ = self.cfg.save();
                        self.refresh_devices();
                    }
                }
                if ui.add(Self::subtle_button(p, "Restart ADB Server")).clicked() {
                    let adb = self.adb.clone();
                    let tx = self.tx.clone();
                    std::thread::spawn(move || {
                        let _ = adb.run(&["kill-server"], false);
                        let res = adb.run(&["start-server"], false);
                        let _ = tx.send(BgMsg::Log(format!("[ADB] Restart server: {}", res.combined())));
                        let _ = tx.send(BgMsg::Status("ADB server restarted.".into()));
                    });
                }
            });

            ui.add_space(16.0);
            Self::hairline(p, ui);
            ui.add_space(12.0);

            ui.horizontal(|ui| {
                if ui.add(Self::subtle_button(p, "Reset Settings to Default")).clicked() {
                    self.cfg = AppConfig::default();
                    self.cfg.show_welcome = false;
                    self.poll_interval_atomic.store(self.cfg.poll_interval_ms, Ordering::Relaxed);
                    Self::apply_style(ctx, &self.cfg);
                    let _ = self.cfg.save();
                    self.status_text = "Settings reset to defaults.".into();
                }
                ui.label(RichText::new(format!("Config: {}", AppConfig::config_path().display())).monospace().color(p.text_muted).size(10.5));
            });
        });
    }

    fn ui_log(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Activity Log").color(p.text_primary).size(21.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(Self::subtle_button(p, "Clear")).clicked() {
                    self.logs.clear();
                }
                if ui.add(Self::subtle_button(p, "Copy All")).clicked() {
                    ui.ctx().copy_text(self.logs.join("\n"));
                    self.status_text = "Log copied to clipboard.".into();
                }
            });
        });
        ui.add_space(10.0);
        Self::hairline(p, ui);
        ui.add_space(8.0);

        egui::Frame::NONE
            .fill(p.plot_bg)
            .corner_radius(CornerRadius::same(6))
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.style_mut().interaction.selectable_labels = true;
                ui.set_min_size(ui.available_size());
                egui::ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
                    for line in &self.logs {
                        let col = if line.contains("FAILED") || line.contains("[ERROR]") || line.contains("[FAIL]") {
                            DANGER
                        } else if line.contains("[WARN]") {
                            WARNING
                        } else if line.contains("[OK]") || line.contains("-> OK") {
                            SUCCESS
                        } else {
                            p.text_primary
                        };
                        ui.label(RichText::new(line).monospace().color(col).size(11.5));
                    }
                });
            });
    }

    fn ui_about(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let p = self.pal();
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(APP_NAME).color(p.text_primary).size(24.0).strong());
                ui.label(RichText::new(format!("{} v{}", APP_SHORT, APP_VERSION)).monospace().color(self.accent()).strong().size(13.0));
            });
            ui.label(
                RichText::new("Zero-Root Android Hardware Profiler, Per-Frame FPS Telemetry & HyperOS Optimizer")
                    .color(p.text_secondary)
                    .size(13.0),
            );
            ui.add_space(4.0);
            ui.label(RichText::new(format!("Created by {}", APP_AUTHOR)).color(p.text_primary).strong().size(12.5));

            ui.add_space(14.0);
            Self::hairline(p, ui);
            ui.add_space(14.0);

            // Updates & Links
            Self::section_label(p, ui, "UPDATES & LINKS");
            let avail_rel = self.update_available.clone();
            ui.horizontal_wrapped(|ui| {
                let chk_lbl = if self.update_checking { "Checking GitHub..." } else { "Check for Updates" };
                let chk_enabled = !self.update_checking && !self.update_installing;
                let chk_btn = if avail_rel.is_some() {
                    Self::subtle_button(p, chk_lbl)
                } else {
                    self.accent_button(chk_lbl)
                };
                if ui.add_enabled(chk_enabled, chk_btn).clicked() {
                    self.update_checking = true;
                    self.update_status = None;
                    let tx = self.tx.clone();
                    std::thread::spawn(move || {
                        let res = check_github_latest_release(GITHUB_REPO);
                        let _ = tx.send(BgMsg::UpdateCheckResult(res));
                    });
                }

                if let Some(rel) = avail_rel {
                    if let Some(zip_url) = rel.zip_url {
                        let inst_lbl = if self.update_installing {
                            format!("Downloading {}...", rel.tag)
                        } else {
                            format!("Download & Install {}", rel.tag)
                        };
                        if ui.add_enabled(!self.update_installing, self.accent_button(&inst_lbl)).clicked() {
                            self.update_installing = true;
                            self.status_text = format!("Downloading UAP {} from GitHub...", rel.tag);
                            self.progress = 0.35;
                            self.update_status = Some((true, format!("Downloading {} and preparing auto-update...", rel.tag)));
                            let tx = self.tx.clone();
                            let tag = rel.tag.clone();
                            std::thread::spawn(move || {
                                let _ = tx.send(BgMsg::Log(format!("[Update] Downloading {}...", zip_url)));
                                let res = download_and_stage_update(GITHUB_REPO, &tag, &zip_url);
                                let _ = tx.send(BgMsg::Progress(if res.is_ok() { 1.0 } else { 0.0 }));
                                let _ = tx.send(BgMsg::UpdateStageResult(res));
                            });
                        }
                    } else if ui.add(self.accent_button(&format!("Open Release {}", rel.tag))).clicked() {
                        ctx.open_url(egui::OpenUrl::new_tab(rel.html_url));
                    }
                }

                if ui.add(Self::subtle_button(p, "GitHub Repository")).clicked() {
                    ctx.open_url(egui::OpenUrl::new_tab(GITHUB_URL));
                }
                if ui.add(Self::subtle_button(p, "Report an Issue")).clicked() {
                    ctx.open_url(egui::OpenUrl::new_tab(format!("{}/issues", GITHUB_URL)));
                }
                if ui.add(Self::subtle_button(p, "Open Setup Guide & Terms")).clicked() {
                    self.welcome_open = true;
                }
            });
            if let Some((ok, ref msg)) = self.update_status {
                ui.add_space(8.0);
                ui.label(RichText::new(msg).color(if ok { SUCCESS } else { WARNING }).size(12.0));
            }

            ui.add_space(16.0);
            Self::hairline(p, ui);
            ui.add_space(14.0);

            // Specs & Info (crisp, zero marketing fluff)
            Self::section_label(p, ui, "INFO");
            egui::Grid::new("about_specs").num_columns(2).spacing([24.0, 7.0]).show(ui, |ui| {
                for (k, v) in [
                    ("Author", APP_AUTHOR),
                    ("Engine", "Native Rust + egui (OpenGL, zero WebView)"),
                    ("Devices", "Universal Android (Snapdragon, MediaTek, Exynos, Tensor) + HyperOS Module"),
                    ("Telemetry", "SurfaceFlinger per-frame latency, ThermalHAL/sysfs provenance, battery fuel gauge"),
                    ("Protected", "Joyose, PowerKeeper, FindDevice, XMSF, PackageInstaller"),
                    ("License", "MIT Open-Source"),
                ] {
                    ui.label(RichText::new(k).color(p.text_muted).size(12.0));
                    ui.label(RichText::new(v).color(p.text_primary).size(12.0));
                    ui.end_row();
                }
            });
        });
    }

    fn ui_welcome_modal(&mut self, ctx: &egui::Context) {
        if !self.welcome_open {
            return;
        }
        let p = self.pal();
        // Dim & lock background window so focus stays strictly on setup guide and output folder selection
        self.draw_modal_scrim(ctx, "welcome_backdrop_scrim");
        egui::Window::new(format!("Welcome to {} ({}) v{}", APP_NAME, APP_SHORT, APP_VERSION))
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .max_width(570.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(p.bg_card)
                    .stroke(Stroke::new(1.5_f32, p.border_strong))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::same(18)),
            )
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Zero-Root Android Hardware Profiler, Per-Frame Telemetry & HyperOS Optimizer")
                        .color(p.text_secondary)
                        .size(12.0),
                );
                ui.add_space(10.0);
                Self::hairline(p, ui);
                ui.add_space(10.0);

                ui.label(RichText::new("1. CHOOSE OUTPUT FOLDER (AUTO-SAVE REPORTS & SCREENSHOTS)").color(self.accent()).strong().size(10.5));
                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.cfg.export_dir)
                            .desired_width(390.0)
                            .hint_text("Documents\\UAP"),
                    );
                    if ui.add(Self::subtle_button(p, "Browse...")).clicked() {
                        if let Some(dir) = rfd::FileDialog::new()
                            .set_directory(self.cfg.output_root())
                            .pick_folder()
                        {
                            self.cfg.export_dir = dir.display().to_string();
                            let _ = self.cfg.save();
                        }
                    }
                });
                ui.label(
                    RichText::new("All screenshots, HTML+CSV benchmark reports, and snapshots save here in 1 click (reports\\, screenshots\\, snapshots\\).")
                        .color(p.text_muted)
                        .size(10.5),
                );
                ui.add_space(4.0);
                ui.checkbox(
                    &mut self.cfg.auto_save_on_stop,
                    RichText::new("Auto-save HTML + CSV report when clicking Stop Monitor").color(p.text_secondary).size(11.5),
                );

                ui.add_space(8.0);
                Self::hairline(p, ui);
                ui.add_space(8.0);

                ui.label(RichText::new("2. QUICK SETUP (REQUIRED BEFORE FIRST USE)").color(self.accent()).strong().size(10.5));
                ui.add_space(5.0);
                for (step, desc) in [
                    ("Enable Developer Options", "Settings > About phone > tap 'Build number' (or 'OS version' on HyperOS) 7 times."),
                    ("Enable USB Debugging", "Developer options > enable 'USB debugging' (on HyperOS, also enable 'USB debugging (Security settings)')."),
                    ("Connect & Authorize", "Plug in via USB and tap 'Allow' on your phone. For unplugged battery wattage monitoring, use Toolbox > Auto-Connect Wi-Fi (1-Click)."),
                ] {
                    ui.label(RichText::new(step).color(p.text_primary).strong().size(12.0));
                    ui.label(RichText::new(desc).color(p.text_secondary).size(11.0));
                    ui.add_space(4.0);
                }

                ui.add_space(6.0);
                Self::hairline(p, ui);
                ui.add_space(8.0);

                ui.label(RichText::new("3. SAFETY, SENSITIVE APPS & TERMS OF USE").color(WARNING).strong().size(10.5));
                ui.add_space(4.0);
                ui.label(
                    RichText::new("• Non-root ADB only - your bootloader stays locked and system partitions remain untouched.\n• Core bootloop-risk packages (Joyose, PowerKeeper, FindDevice, XMSF, PackageInstaller) are hard-protected.\n• Tweaks marked EXPERIMENTAL alter system power/thermal behavior; use with a cooler and at your own discretion.\n• Banking, e-wallet, government, and anti-cheat apps may block access while Developer Options, USB Debugging, or Wireless ADB are ON. When finished, click 'Exit Dev Mode (Safe)' (and reboot once if you used Wireless ADB) to restore normal non-developer status.\n• All tweaks can be undone via 'Revert All to Stock' or 'Restore Selected'.")
                        .color(p.text_secondary)
                        .size(11.0),
                );

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.checkbox(
                        &mut self.welcome_dont_show,
                        RichText::new("Don't show this again").color(p.text_primary).size(12.0),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(self.accent_button("I Understand - Get Started")).clicked() {
                            let _ = self.cfg.output_root();
                            self.welcome_open = false;
                            self.cfg.show_welcome = !self.welcome_dont_show;
                            let _ = self.cfg.save();
                        }
                    });
                });
            });
    }
}

impl eframe::App for UapApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.titlebar_applied {
            self.titlebar_applied = apply_windows_titlebar(WINDOW_TITLE, self.cfg.dark_mode);
        }
        self.drain_bg();
        if self.pending_self_update_exit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if self.perf_running.load(Ordering::Relaxed)
            || self.busy
            || self.update_checking
            || self.update_installing
        {
            ctx.request_repaint_after(Duration::from_millis(250));
        } else {
            ctx.request_repaint_after(Duration::from_millis(900));
        }

        let p = self.pal();

        // Responsive Left Sidebar
        let sidebar_w = if ctx.screen_rect().width() < 1050.0 { 168.0 } else { 206.0 };
        egui::SidePanel::left("sidebar")
            .exact_width(sidebar_w)
            .resizable(false)
            .frame(egui::Frame::NONE.fill(p.bg_sidebar).stroke(Stroke::new(1.0_f32, p.border)).inner_margin(egui::Margin::same(14)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(APP_SHORT).color(p.text_primary).size(20.0).strong());
                    ui.add_space(4.0);
                    egui::Frame::NONE
                        .fill(p.bg_card)
                        .stroke(Stroke::new(1.0_f32, p.border))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(egui::Margin::symmetric(5, 1))
                        .show(ui, |ui| {
                            ui.label(RichText::new(format!("v{}", APP_VERSION)).monospace().color(p.text_muted).size(10.0));
                        });
                });
                ui.label(RichText::new("Universal Android Profiler").color(p.text_muted).size(10.5));
                ui.add_space(14.0);

                let navs = [
                    (NavTab::Dashboard, "Dashboard"),
                    (NavTab::Monitor, "Live Monitor"),
                    (NavTab::Sensors, "Hardware Sensors"),
                    (NavTab::Tweaks, "Tweaks & Gaming"),
                    (NavTab::Debloater, "Debloater"),
                    (NavTab::Toolbox, "Toolbox & ADB"),
                    (NavTab::Settings, "Settings"),
                    (NavTab::Log, "Activity Log"),
                    (NavTab::About, "About"),
                ];
                for (t, label) in navs {
                    let active = self.tab == t;
                    let w = ui.available_width();
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 32.0), egui::Sense::click());
                    if active {
                        ui.painter().rect_filled(rect, CornerRadius::same(6), p.bg_hover);
                        let bar = egui::Rect::from_min_max(
                            egui::pos2(rect.left(), rect.top() + 6.0),
                            egui::pos2(rect.left() + 3.0, rect.bottom() - 6.0),
                        );
                        ui.painter().rect_filled(bar, CornerRadius::same(2), self.accent());
                    } else if resp.hovered() {
                        ui.painter().rect_filled(rect, CornerRadius::same(6), p.bg_card);
                    }
                    let txt_col = if active { p.text_primary } else { p.text_secondary };
                    ui.painter().text(
                        egui::pos2(rect.left() + 14.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        label,
                        egui::FontId::proportional(13.0),
                        txt_col,
                    );
                    if resp.clicked() {
                        self.tab = t;
                    }
                    ui.add_space(2.0);
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.label(RichText::new(format!("by {}", APP_AUTHOR)).color(p.text_muted).size(10.0));
                    let col = if self.adb.adb_path.is_some() { SUCCESS } else { DANGER };
                    ui.label(RichText::new(format!("● {}", self.adb.short_path_label())).color(col).size(11.0));
                    ui.add_space(6.0);
                    let mode_lbl = if self.cfg.dark_mode { "Light Mode" } else { "Dark Mode" };
                    let mode_btn = Self::subtle_button(p, mode_lbl).min_size(Vec2::new(ui.available_width(), 28.0));
                    if ui.add(mode_btn).clicked() {
                        self.cfg.dark_mode = !self.cfg.dark_mode;
                        Self::apply_style(ctx, &self.cfg);
                        let _ = self.cfg.save();
                    }
                    ui.add_space(8.0);
                    Self::hairline(p, ui);
                });
            });

        // Bottom Status Bar (larger, high-contrast vivid semantic status in both Dark & Light mode)
        let st_lower = self.status_text.to_lowercase();
        let is_err = (st_lower.contains("failed") && !st_lower.contains("0 failed"))
            || st_lower.contains("error")
            || st_lower.contains("not found")
            || st_lower.contains("unauthorized")
            || st_lower.contains("disconnected");
        let is_ok = !is_err
            && (st_lower.contains("0 failed")
                || st_lower.contains("ok")
                || st_lower.contains("connected")
                || st_lower.contains("exported")
                || st_lower.contains("saved")
                || st_lower.contains("successfully")
                || st_lower.contains("complete")
                || st_lower.contains("pinned")
                || st_lower.contains("running")
                || st_lower.contains("restarted"));
        let is_dark = self.cfg.dark_mode;
        let (st_col, bar_col) = if self.busy {
            let c = if is_dark { POCO_YELLOW } else { Color32::from_rgb(180, 83, 9) };
            (c, POCO_YELLOW)
        } else if is_err {
            let c = if is_dark { Color32::from_rgb(248, 113, 113) } else { Color32::from_rgb(220, 38, 38) };
            (c, DANGER)
        } else if is_ok {
            let c = if is_dark { Color32::from_rgb(34, 197, 94) } else { Color32::from_rgb(21, 128, 61) };
            (c, SUCCESS)
        } else {
            (p.text_primary, self.accent())
        };

        egui::TopBottomPanel::bottom("footer")
            .exact_height(38.0)
            .frame(egui::Frame::NONE.fill(p.bg_sidebar).stroke(Stroke::new(1.0_f32, p.border)).inner_margin(egui::Margin::symmetric(16, 8)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("●").color(st_col).size(12.0));
                    ui.label(RichText::new(&self.status_text).color(st_col).strong().size(13.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add(egui::ProgressBar::new(self.progress).desired_width(180.0).desired_height(8.0).fill(bar_col));
                    });
                });
            });

        // Main Content Canvas
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(p.bg_main).inner_margin(egui::Margin::symmetric(24, 18)))
            .show(ctx, |ui| match self.tab {
                NavTab::Dashboard => self.ui_dashboard(ui),
                NavTab::Monitor => self.ui_monitor(ui),
                NavTab::Sensors => self.ui_sensors(ui),
                NavTab::Tweaks => self.ui_tweaks(ui),
                NavTab::Debloater => self.ui_debloater(ui),
                NavTab::Toolbox => self.ui_toolbox(ui),
                NavTab::Settings => self.ui_settings(ui, ctx),
                NavTab::Log => self.ui_log(ui),
                NavTab::About => self.ui_about(ui, ctx),
            });

        // Welcome & Setup Modal
        self.ui_welcome_modal(ctx);

        // Confirmation Modal (with dimmed focus scrim)
        if let Some((title, body, _)) = self.confirm_modal.as_ref().map(|(t, b, _)| (t.clone(), b.clone(), ())) {
            let mut decision: Option<bool> = None;
            self.draw_modal_scrim(ctx, "confirm_backdrop_scrim");
            egui::Window::new(title)
                .order(egui::Order::Foreground)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(RichText::new(body).color(p.text_primary));
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if ui.add(self.accent_button("Confirm")).clicked() {
                            decision = Some(true);
                        }
                        if ui.add(Self::subtle_button(p, "Cancel")).clicked() {
                            decision = Some(false);
                        }
                    });
                });
            if let Some(yes) = decision {
                let action = self.confirm_modal.take().map(|(_, _, a)| a);
                if yes {
                    if let Some(act) = action {
                        match act {
                            ConfirmAction::RevertAll => {
                                self.active_preset = None;
                                let is_hyperos = self.adb.serial.is_none() || self.device_info.is_hyperos;
                                let mut steps = Vec::new();
                                for t in TWEAKS {
                                    if t.hyperos_only && !is_hyperos {
                                        continue;
                                    }
                                    for cmd in t.revert_commands {
                                        steps.push((format!("Revert {}", t.name), cmd.iter().map(|s| s.to_string()).collect()));
                                    }
                                }
                                self.run_batch(steps, "Revert All Defaults".into(), true);
                            }
                            ConfirmAction::ApplyPreset(name) => {
                                self.active_preset = Some(name.clone());
                                let hz = self.effective_target_hz();
                                let is_hyperos = self.adb.serial.is_none() || self.device_info.is_hyperos;
                                if let Some(pr) = PRESETS.iter().find(|x| x.name == name) {
                                    let mut steps = Vec::new();
                                    for t in TWEAKS {
                                        let on = (!t.hyperos_only || is_hyperos) && pr.tweaks.contains(&t.id);
                                        self.tweak_checked.insert(t.id.to_string(), on);
                                        if on {
                                            steps.extend(build_tweak_commands(t, hz, is_hyperos));
                                        }
                                    }
                                    self.run_batch(steps, format!("Preset: {}", name), true);
                                }
                            }
                            ConfirmAction::Debloat(mode, pkgs) => {
                                self.run_debloat(mode, pkgs);
                            }
                            ConfirmAction::Reboot(mode) => {
                                let adb = self.adb.clone();
                                let tx = self.tx.clone();
                                std::thread::spawn(move || {
                                    let res = adb.reboot(&mode);
                                    let _ = tx.send(BgMsg::Log(format!("[Reboot {}] {}", mode, res.combined())));
                                    let _ = tx.send(BgMsg::Status(format!("Rebooting ({})...", mode)));
                                });
                            }
                            ConfirmAction::ExitDevMode => {
                                self.stop_perf_monitor();
                                let adb = self.adb.clone();
                                let tx = self.tx.clone();
                                std::thread::spawn(move || {
                                    let _ = tx.send(BgMsg::Busy(true));
                                    let _ = tx.send(BgMsg::Status("Disabling Developer Options & ADB...".into()));
                                    let res = adb.exit_dev_mode();
                                    let _ = tx.send(BgMsg::Log(format!("[Exit Dev Mode] Disabled adb_wifi_enabled, development_settings_enabled & adb_enabled ({})", if res.ok { "OK" } else { "Sent" })));
                                    let _ = tx.send(BgMsg::DevicesUpdated {
                                        devices: vec![],
                                        active_serial: None,
                                        info: DeviceInfo::default(),
                                        error: Some("Developer Mode & ADB disabled. Restart phone once if you used Wireless ADB.".into()),
                                    });
                                    let _ = tx.send(BgMsg::Progress(1.0));
                                    let _ = tx.send(BgMsg::Status("Exited Developer Mode safely. Reboot once if Wireless ADB was used.".into()));
                                    let _ = tx.send(BgMsg::Busy(false));
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.perf_running.store(false, Ordering::Relaxed);
        self.watcher_stop.store(true, Ordering::Relaxed);
        let _ = self.cfg.save();
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(WINDOW_TITLE)
            .with_icon(Arc::new(theme::app_icon()))
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([720.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        WINDOW_TITLE,
        options,
        Box::new(|cc| Ok(Box::new(UapApp::new(cc)))),
    )
}
