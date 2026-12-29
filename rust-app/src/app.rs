use crate::adb::{
    launch_self_update_helper, AdbClient, DeviceEntry, DeviceInfo, ReleaseInfo,
};
use crate::config::{AppConfig, APP_VERSION};
use crate::debloater::{
    disable_package, restore_package, scan_packages, uninstall_package, CURATED_BLOAT,
};
use crate::report::{export_csv, export_html_report};
use crate::telemetry::{compute_summary, PerfSample, SessionSummary, TelemetryMonitor};
use crate::theme::{apply_visuals, apply_windows_titlebar, Palette, POCO_YELLOW};
use crate::tweaks::TWEAKS;
use eframe::egui::{self, Color32};
use std::collections::{BTreeMap, HashMap};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc::{self, Receiver, Sender},
    Arc,
};
use std::time::{Duration, Instant};

pub(crate) const WINDOW_TITLE: &str = "Universal Android Profiler (UAP)";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum NavTab {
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
pub(crate) enum SensorViewMode {
    Grid,
    Graphs,
    ThermalMap,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SensorMetricMode {
    Live,
    Avg,
    Peak,
    All,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct MetricAgg {
    pub(crate) cur: f32,
    pub(crate) min: f32,
    pub(crate) max: f32,
    pub(crate) sum: f64,
    pub(crate) count: u64,
}

impl MetricAgg {
    pub(crate) fn push(&mut self, v: f32) {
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

    pub(crate) fn avg(&self) -> f32 {
        if self.count == 0 { 0.0 } else { (self.sum / self.count as f64) as f32 }
    }

    pub(crate) fn pick(&self, mode: SensorMetricMode) -> f32 {
        match mode {
            SensorMetricMode::Live | SensorMetricMode::All => self.cur,
            SensorMetricMode::Avg => self.avg(),
            SensorMetricMode::Peak => self.max,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct CoreAgg {
    pub(crate) load: MetricAgg,
    pub(crate) mhz: MetricAgg,
    pub(crate) temp: MetricAgg,
}

pub(crate) struct QrPairSession {
    pub(crate) qr_matrix: Vec<bool>,
    pub(crate) qr_width: usize,
    pub(crate) status: String,
    pub(crate) done: bool,
    pub(crate) error: bool,
    pub(crate) stop: Arc<AtomicBool>,
}

pub(crate) enum BgMsg {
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
    SetupFlags {
        security_ok: bool,
        wireless_ok: bool,
    },
    QrPairStatus {
        status: String,
        done: bool,
        error: bool,
    },
    PackageStates(HashMap<String, String>),
    PerfTick(PerfSample),
    WifiIpDetected(String),
    ShellOutput(String),
    UpdateCheckResult(Result<ReleaseInfo, String>),
    UpdateStageResult(Result<std::path::PathBuf, String>),
}

pub(crate) enum ConfirmAction {
    RevertAll,
    ApplyPreset(String),
    Debloat(String, Vec<String>),
    Reboot(String),
    ExitDevMode,
}

pub(crate) struct UapApp {
    pub(crate) cfg: AppConfig,
    pub(crate) tab: NavTab,
    pub(crate) adb: AdbClient,
    pub(crate) devices: Vec<DeviceEntry>,
    pub(crate) conn_filter: String,
    pub(crate) device_info: DeviceInfo,
    pub(crate) conn_error: Option<String>,
    pub(crate) busy: bool,
    pub(crate) status_text: String,
    pub(crate) progress: f32,
    pub(crate) logs: Vec<String>,

    // Welcome / Onboarding & Native Chrome
    pub(crate) welcome_open: bool,
    pub(crate) welcome_dont_show: bool,
    pub(crate) welcome_active: Arc<AtomicBool>,
    pub(crate) adb_security_ok: bool,
    pub(crate) adb_wireless_ok: bool,
    pub(crate) titlebar_applied: bool,
    pub(crate) active_preset: Option<String>,

    // Tweaks, Debloater & Toolbox state
    pub(crate) tweak_checked: HashMap<String, bool>,
    pub(crate) bloat_checked: HashMap<String, bool>,
    pub(crate) package_states: HashMap<String, String>,
    pub(crate) bloat_search: String,
    pub(crate) bloat_risk_filter: String,
    pub(crate) wifi_ip: String,
    pub(crate) game_pkg: String,
    pub(crate) game_mode: String,
    pub(crate) game_downscale: String,
    pub(crate) game_fps: String,
    pub(crate) notif_pkg: String,
    pub(crate) quick_shell_cmd: String,
    pub(crate) quick_shell_out: String,

    // Live Telemetry & Baseline Compare
    pub(crate) sensor_view: SensorViewMode,
    pub(crate) sensor_metric: SensorMetricMode,
    pub(crate) perf_running: Arc<AtomicBool>,
    pub(crate) poll_interval_atomic: Arc<AtomicU64>,
    pub(crate) watcher_stop: Arc<AtomicBool>,
    pub(crate) perf_override_pkg: String,
    pub(crate) perf_samples: Vec<PerfSample>,
    pub(crate) perf_summary: SessionSummary,
    pub(crate) baseline_summary: Option<SessionSummary>,
    pub(crate) core_agg: [CoreAgg; 8],
    pub(crate) cpu_cluster_agg: BTreeMap<String, MetricAgg>,
    pub(crate) gpu_agg: BTreeMap<String, MetricAgg>,
    pub(crate) npu_agg: BTreeMap<String, MetricAgg>,
    pub(crate) extra_agg: BTreeMap<String, MetricAgg>,
    pub(crate) sensor_agg: HashMap<String, MetricAgg>,

    // Update checker & 1-click self-updater state
    pub(crate) update_checking: bool,
    pub(crate) update_installing: bool,
    pub(crate) update_available: Option<ReleaseInfo>,
    pub(crate) update_status: Option<(bool, String)>,
    pub(crate) pending_self_update_exit: bool,

    // Confirm & QR pairing modals
    pub(crate) confirm_modal: Option<(String, String, ConfirmAction)>,
    pub(crate) qr_pair: Option<QrPairSession>,

    pub(crate) tx: Sender<BgMsg>,
    pub(crate) rx: Receiver<BgMsg>,
}


impl UapApp {
    pub(crate) fn new(cc: &eframe::CreationContext<'_>) -> Self {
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
            welcome_active: Arc::new(AtomicBool::new(welcome_open)),
            adb_security_ok: false,
            adb_wireless_ok: false,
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
            qr_pair: None,
            tx,
            rx,
        };
        app.start_adb_watcher();
        app
    }

    pub(crate) fn start_adb_watcher(&self) {
        let tx = self.tx.clone();
        let stop = self.watcher_stop.clone();
        let welcome_active = self.welcome_active.clone();
        let mut adb = self.adb.clone();
        std::thread::spawn(move || {
            let mut last_sig = String::from("__INIT__");
            let mut last_flags = (false, false);
            let mut last_is_hyperos = true;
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
                                last_is_hyperos = info.is_hyperos;
                                let (sec_ok, wifi_prop) = adb.probe_setup_flags(last_is_hyperos);
                                let wireless_ok = wifi_prop || ready.iter().any(|d| d.is_wireless());
                                last_flags = (sec_ok, wireless_ok);
                                let model = info.model.clone();
                                let _ = tx.send(BgMsg::Log(format!("[Auto-ADB] Connected: {} ({})", model, active)));
                                let _ = tx.send(BgMsg::DevicesUpdated {
                                    devices: devs,
                                    active_serial: Some(active.clone()),
                                    info,
                                    error: None,
                                });
                                let _ = tx.send(BgMsg::SetupFlags { security_ok: sec_ok, wireless_ok });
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
                                last_flags = (false, false);
                                let _ = tx.send(BgMsg::DevicesUpdated {
                                    devices: devs,
                                    active_serial: None,
                                    info: DeviceInfo::default(),
                                    error: Some(msg.into()),
                                });
                                let _ = tx.send(BgMsg::SetupFlags { security_ok: false, wireless_ok: false });
                                let _ = tx.send(BgMsg::Progress(0.0));
                                let _ = tx.send(BgMsg::Status("Listening for ADB devices...".into()));
                            }
                        } else if welcome_active.load(Ordering::Relaxed)
                            && adb.serial.is_some()
                            && !(last_flags.0 && last_flags.1)
                        {
                            let (sec_ok, wifi_prop) = adb.probe_setup_flags(last_is_hyperos);
                            let wireless_ok = wifi_prop || devs.iter().any(|d| d.state == "device" && d.is_wireless());
                            if (sec_ok, wireless_ok) != last_flags {
                                last_flags = (sec_ok, wireless_ok);
                                let _ = tx.send(BgMsg::SetupFlags { security_ok: sec_ok, wireless_ok });
                            }
                        }
                    }
                }
                for _ in 0..15 {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        });
    }

    pub(crate) fn setup_fonts(ctx: &egui::Context) {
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

    pub(crate) fn apply_style(ctx: &egui::Context, cfg: &AppConfig) {
        apply_visuals(ctx, cfg);
        let _ = apply_windows_titlebar(WINDOW_TITLE, cfg.dark_mode);
    }

    pub(crate) fn pal(&self) -> Palette {
        Palette::for_mode(self.cfg.dark_mode)
    }

    pub(crate) fn accent(&self) -> Color32 {
        POCO_YELLOW
    }

    pub(crate) fn effective_target_hz(&self) -> u32 {
        if self.cfg.target_refresh_hz > 0 {
            self.cfg.target_refresh_hz
        } else if self.device_info.max_refresh_hz >= 60 {
            self.device_info.max_refresh_hz
        } else {
            120
        }
    }

    pub(crate) fn push_log(&mut self, msg: impl Into<String>) {
        let ts = chrono::Local::now().format("%H:%M:%S");
        self.logs.push(format!("[{}] {}", ts, msg.into()));
        if self.logs.len() > 1500 {
            self.logs.drain(0..500);
        }
    }

    pub(crate) fn drain_bg(&mut self) {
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
                BgMsg::SetupFlags { security_ok, wireless_ok } => {
                    self.adb_security_ok = security_ok;
                    self.adb_wireless_ok = wireless_ok;
                }
                BgMsg::QrPairStatus { status, done, error } => {
                    if let Some(ref mut qr) = self.qr_pair {
                        qr.status = status;
                        qr.done = done;
                        qr.error = error;
                    }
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
                    for (dst, src) in [
                        (&mut self.cpu_cluster_agg, &sample.cpu_cluster_temps),
                        (&mut self.gpu_agg, &sample.gpu_temps),
                        (&mut self.npu_agg, &sample.npu_temps),
                        (&mut self.extra_agg, &sample.extra_temps),
                    ] {
                        for (k, &v) in src {
                            dst.entry(k.clone()).or_default().push(v);
                        }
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

    pub(crate) fn refresh_devices(&mut self) {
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
                        let (security_ok, wifi_prop) = adb.probe_setup_flags(info.is_hyperos);
                        let wireless_ok = wifi_prop || ready.iter().any(|d| d.is_wireless());
                        let model = info.model.clone();
                        let _ = tx.send(BgMsg::DevicesUpdated {
                            devices: devs,
                            active_serial: Some(active.clone()),
                            info,
                            error: None,
                        });
                        let _ = tx.send(BgMsg::SetupFlags { security_ok, wireless_ok });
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
                        let _ = tx.send(BgMsg::SetupFlags { security_ok: false, wireless_ok: false });
                        let _ = tx.send(BgMsg::Progress(0.0));
                        let _ = tx.send(BgMsg::Status("Not connected".into()));
                    }
                }
            }
            let _ = tx.send(BgMsg::Busy(false));
        });
    }

    pub(crate) fn run_batch(&mut self, steps: Vec<(String, Vec<String>)>, label: String, refresh_after: bool) {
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

    pub(crate) fn auto_connect_wireless(&mut self) {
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

    pub(crate) fn cancel_qr_pairing(&mut self) {
        if let Some(qr) = self.qr_pair.take() {
            qr.stop.store(true, Ordering::Relaxed);
        }
    }

    pub(crate) fn start_qr_pairing(&mut self) {
        self.cancel_qr_pairing();
        let now_ns = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(1);
        let seed = now_ns ^ ((std::process::id() as u128) << 32);
        let svc_name = format!("studio-uap{:06x}", (seed & 0x00ff_ffff) as u32);
        let pass = format!("{:08x}", ((seed >> 24) & 0xffff_ffff) as u32);
        let payload = format!("WIFI:T:ADB;S:{};P:{};;", svc_name, pass);

        let Ok(code) = qrcode::QrCode::new(payload.as_bytes()) else {
            self.push_log("[ERROR] Failed to generate QR code.");
            return;
        };
        let qr_width = code.width();
        let qr_matrix: Vec<bool> = code
            .into_colors()
            .into_iter()
            .map(|c| c == qrcode::Color::Dark)
            .collect();

        let stop = Arc::new(AtomicBool::new(false));
        self.qr_pair = Some(QrPairSession {
            qr_matrix,
            qr_width,
            status: "Waiting for phone to scan QR code...".into(),
            done: false,
            error: false,
            stop: stop.clone(),
        });

        let tx = self.tx.clone();
        let adb = self.adb.clone();
        self.push_log(format!("[QR Pair] Listening on mDNS for '{}'...", svc_name));
        std::thread::spawn(move || {
            let started = Instant::now();
            while !stop.load(Ordering::Relaxed) && started.elapsed() < Duration::from_secs(120) {
                let svcs = adb.mdns_services();
                let mut matches: Vec<String> = svcs
                    .into_iter()
                    .filter(|(inst, svc, _)| {
                        svc.contains("_adb-tls-pairing") && (inst == &svc_name || inst.starts_with(&svc_name))
                    })
                    .map(|(_, _, addr)| addr)
                    .collect();
                // Prefer IPv4 (`192.168.x.x:port`) over link-local/IPv6 if both are advertised
                matches.sort_by_key(|a| if a.matches(':').count() == 1 { 0 } else { 1 });

                if let Some(first_addr) = matches.first().cloned() {
                    let _ = tx.send(BgMsg::QrPairStatus {
                        status: format!("Scanned! Pairing with {}...", first_addr),
                        done: false,
                        error: false,
                    });
                    // Wait briefly for Android's TLS pairing listener to finish binding after mDNS publish
                    std::thread::sleep(Duration::from_millis(450));

                    let mut paired_host = String::new();
                    let mut paired_ok = false;
                    let mut last_err = String::new();

                    for attempt in 1..=4 {
                        if stop.load(Ordering::Relaxed) {
                            return;
                        }
                        let cur_matches: Vec<String> = adb
                            .mdns_services()
                            .into_iter()
                            .filter(|(inst, svc, _)| {
                                svc.contains("_adb-tls-pairing") && (inst == &svc_name || inst.starts_with(&svc_name))
                            })
                            .map(|(_, _, addr)| addr)
                            .collect();
                        let raw_addr = cur_matches
                            .iter()
                            .find(|a| a.matches(':').count() == 1)
                            .or_else(|| cur_matches.first())
                            .cloned()
                            .unwrap_or_else(|| first_addr.clone());

                        // Ensure bare IPv6 (`fe80::1:37891`) has brackets around host
                        let pair_addr = if raw_addr.matches(':').count() > 1 && !raw_addr.starts_with('[') {
                            match raw_addr.rsplit_once(':') {
                                Some((h, p)) => format!("[{}]:{}", h, p),
                                None => raw_addr.clone(),
                            }
                        } else {
                            raw_addr.clone()
                        };
                        let host = pair_addr.rsplit_once(':').map(|(h, _)| h.to_string()).unwrap_or_default();

                        let p_res = adb.pair_wireless(&pair_addr, &pass);
                        let combined = p_res.combined();
                        let _ = tx.send(BgMsg::Log(format!("[QR Pair #{}/4] adb pair {}: {}", attempt, pair_addr, combined)));
                        if p_res.ok || combined.to_lowercase().contains("successfully paired") {
                            paired_ok = true;
                            paired_host = host;
                            break;
                        }
                        last_err = combined.lines().next().unwrap_or("pairing failed").to_string();
                        if attempt < 4 {
                            let _ = tx.send(BgMsg::QrPairStatus {
                                status: format!("Retrying pairing ({}/4) with {}...", attempt + 1, pair_addr),
                                done: false,
                                error: false,
                            });
                            std::thread::sleep(Duration::from_millis(750));
                        }
                    }

                    if !paired_ok {
                        let hint = if last_err.contains("protocol fault") {
                            "Pairing refused by phone/firewall (check same Wi-Fi, no VPN, Windows Firewall allows adb.exe)."
                        } else {
                            &last_err
                        };
                        let _ = tx.send(BgMsg::QrPairStatus {
                            status: format!("Pairing failed: {}", hint),
                            done: true,
                            error: true,
                        });
                        return;
                    }
                    let host = paired_host;

                    let _ = tx.send(BgMsg::QrPairStatus {
                        status: "Paired! Connecting wireless ADB...".into(),
                        done: false,
                        error: false,
                    });
                    let mut connected_serial: Option<String> = None;
                    for _ in 0..14 {
                        if stop.load(Ordering::Relaxed) {
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(750));
                        // 1. Check if mDNS advertises _adb-tls-connect on the same host and connect explicitly
                        let cur_svcs = adb.mdns_services();
                        if let Some((_, _, conn_addr)) = cur_svcs.iter().find(|(_, svc, a)| {
                            svc.contains("_adb-tls-connect") && (!host.is_empty() && a.starts_with(&host))
                        }) {
                            let c_res = adb.connect_wireless(conn_addr);
                            let _ = tx.send(BgMsg::Log(format!("[QR Pair] adb connect {}: {}", conn_addr, c_res.combined())));
                        }
                        if let Ok(devs) = adb.list_devices() {
                            if let Some(serial) = devs
                                .iter()
                                .find(|d| {
                                    d.state == "device"
                                        && d.is_wireless()
                                        && (host.is_empty() || d.serial.starts_with(&host) || d.serial.contains("_adb-tls-connect"))
                                })
                                .map(|d| d.serial.clone())
                            {
                                connected_serial = Some(serial.clone());
                                let mut adb_w = adb.clone();
                                adb_w.serial = Some(serial.clone());
                                let info = adb_w.get_device_info();
                                let (security_ok, _) = adb_w.probe_setup_flags(info.is_hyperos);
                                let model = info.model.clone();
                                let _ = tx.send(BgMsg::DevicesUpdated {
                                    devices: devs,
                                    active_serial: Some(serial),
                                    info,
                                    error: None,
                                });
                                let _ = tx.send(BgMsg::SetupFlags { security_ok, wireless_ok: true });
                                let _ = tx.send(BgMsg::Status(format!("Wireless ADB connected: {}", model)));
                                let _ = tx.send(BgMsg::QrPairStatus {
                                    status: format!("Connected to {} via Wi-Fi!", model),
                                    done: true,
                                    error: false,
                                });
                                break;
                            }
                        }
                    }
                    if connected_serial.is_none() {
                        let _ = tx.send(BgMsg::QrPairStatus {
                            status: "Paired! If not connected yet, enter IP:Port shown under Wireless debugging.".into(),
                            done: true,
                            error: false,
                        });
                    }
                    return;
                }
                for _ in 0..8 {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
            if !stop.load(Ordering::Relaxed) {
                let _ = tx.send(BgMsg::QrPairStatus {
                    status: "QR timed out - click Regenerate QR to try again.".into(),
                    done: true,
                    error: true,
                });
            }
        });
    }

    pub(crate) fn start_perf_monitor(&mut self) {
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

    pub(crate) fn open_folder(path: &std::path::Path) {
        let _ = std::fs::create_dir_all(path);
        #[cfg(windows)]
        {
            let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
        }
    }

    pub(crate) fn export_session_auto(&mut self) {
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

    pub(crate) fn capture_screenshot_auto(&mut self) {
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

    pub(crate) fn stop_perf_monitor(&mut self) {
        if self.perf_running.swap(false, Ordering::Relaxed) {
            self.push_log(format!("[Telemetry] Monitor stopped ({} samples).", self.perf_samples.len()));
            if self.cfg.auto_save_on_stop && !self.perf_samples.is_empty() {
                self.export_session_auto();
            } else {
                self.status_text = "Live monitor stopped.".into();
            }
        }
    }

    pub(crate) fn reset_perf_session(&mut self) {
        self.perf_samples.clear();
        self.perf_summary = SessionSummary::default();
        self.core_agg = [CoreAgg::default(); 8];
        self.cpu_cluster_agg.clear();
        self.gpu_agg.clear();
        self.npu_agg.clear();
        self.extra_agg.clear();
        self.sensor_agg.clear();
    }

    pub(crate) fn scan_bloat(&mut self) {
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

    pub(crate) fn run_debloat(&mut self, action: String, pkgs: Vec<String>) {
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
}
