mod fps;
mod system;
mod thermal;
#[cfg(test)]
mod tests;

pub use fps::*;
pub use system::*;
pub use thermal::*;

use crate::adb::AdbClient;
use fps::IGNORED_LAYER_MARKERS;
use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

pub(super) const NS_PER_SEC: f64 = 1_000_000_000.0;
pub(super) const NS_PER_MS: f64 = 1_000_000.0;
pub(super) const PENDING_FENCE_THRESHOLD: u64 = 9_000_000_000_000_000_000;


#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SensorSource {
    HalDirect,
    SysfsDirect,
    ClusterZone,
    Calculated,
    #[default]
    Unavailable,
}

impl SensorSource {
    pub fn tag(&self) -> &'static str {
        match self {
            SensorSource::HalDirect => "HAL",
            SensorSource::SysfsDirect => "Sysfs",
            SensorSource::ClusterZone => "Cluster",
            SensorSource::Calculated => "Calc",
            SensorSource::Unavailable => "N/A",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            SensorSource::HalDirect => "Direct HAL sensor",
            SensorSource::SysfsDirect => "Direct kernel sysfs",
            SensorSource::ClusterZone => "Aggregate cluster zone",
            SensorSource::Calculated => "Derived calculation",
            SensorSource::Unavailable => "Restricted / unavailable",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChargingState {
    Discharging,
    ChargingUsb,
    ChargingAc,
    ChargingWireless,
    NotCharging,
    Full,
    #[default]
    Unknown,
}

impl ChargingState {
    pub fn label(&self) -> &'static str {
        match self {
            ChargingState::Discharging => "Discharging",
            ChargingState::ChargingUsb => "Charging (USB)",
            ChargingState::ChargingAc => "Charging (AC)",
            ChargingState::ChargingWireless => "Charging (Wireless)",
            ChargingState::NotCharging => "Not Charging",
            ChargingState::Full => "Full",
            ChargingState::Unknown => "Unknown",
        }
    }

    pub fn short_tag(&self) -> &'static str {
        match self {
            ChargingState::Discharging => "Discharge",
            ChargingState::ChargingUsb => "USB Net",
            ChargingState::ChargingAc => "AC Charge",
            ChargingState::ChargingWireless => "Wireless",
            ChargingState::NotCharging => "Idle",
            ChargingState::Full => "Full",
            ChargingState::Unknown => "Unknown",
        }
    }

    pub fn is_external_power(&self) -> bool {
        matches!(
            self,
            ChargingState::ChargingUsb
                | ChargingState::ChargingAc
                | ChargingState::ChargingWireless
                | ChargingState::Full
        )
    }
}

#[derive(Debug, Clone, Default)]
pub struct CoreMetric {
    pub core_id: usize,
    pub load_pct: f32,
    pub cur_mhz: u32,
    pub max_mhz: u32,
    pub temp_c: Option<f32>,
}

#[derive(Debug, Clone, Default)]
pub struct MemoryBreakdown {
    pub total_mb: f32,
    pub used_mb: f32,
    pub available_mb: f32,
    pub free_mb: f32,
    pub cached_mb: f32,
    pub buffers_mb: f32,
    pub swap_total_mb: f32,
    pub swap_used_mb: f32,
}

#[derive(Debug, Clone, Default)]
pub struct PerfSample {
    pub timestamp: f64,
    pub wall_time: String,
    pub package: String,
    pub fps: f32,
    pub frame_time_ms: f32,
    pub refresh_period_ms: f32,
    pub frame_deltas_ms: Vec<f32>,
    pub missed_frame_count: u32,
    pub jank_count: u32,
    pub big_jank_count: u32,
    pub cpu_pct: f32,
    pub cpu_max_mhz: u32,
    pub cpu_cluster_mhz: String,
    pub cpu_temp_c: Option<f32>,
    pub cpu_temp_source: SensorSource,
    pub gpu_temp_c: Option<f32>,
    pub gpu_temp_source: SensorSource,
    pub gpu_util_pct: Option<f32>,
    pub gpu_clock_mhz: Option<u32>,
    pub gpu_vram_mb: Option<f32>,
    pub battery_temp_c: Option<f32>,
    pub skin_temp_c: Option<f32>,
    pub power_w: Option<f32>,
    pub current_ma: Option<f32>,
    pub current_ma_raw: Option<f32>,
    pub voltage_v: Option<f32>,
    pub power_source: SensorSource,
    pub charging_state: ChargingState,
    pub battery_level: Option<i32>,
    pub thermal_status: i32,
    pub ram_used_mb: f32,
    pub ram_total_mb: f32,
    pub app_ram_mb: Option<f32>,
    pub cores: Vec<CoreMetric>,
    pub cpu_cluster_temps: BTreeMap<String, f32>,
    pub gpu_temps: BTreeMap<String, f32>,
    pub npu_temps: BTreeMap<String, f32>,
    pub extra_temps: BTreeMap<String, f32>,
    pub memory: MemoryBreakdown,
    pub active_layer: String,
    pub gpu_model: String,
}

#[derive(Debug, Clone, Default)]
pub struct SessionSummary {
    pub duration_sec: f64,
    pub package: String,
    pub samples_count: usize,
    pub total_frames: usize,
    pub display_refresh_hz: f32,
    pub avg_fps: f32,
    pub min_fps: f32,
    pub max_fps: f32,
    pub low_1pct_fps: f32,
    pub low_01pct_fps: f32,
    pub per_frame_stats: bool,
    pub fps_stddev: f32,
    pub pct_120: f32,
    pub pct_90: f32,
    pub pct_60: f32,
    pub pct_low: f32,
    pub avg_frame_time_ms: f32,
    pub p95_frame_time_ms: f32,
    pub p99_frame_time_ms: f32,
    pub total_missed_frames: u32,
    pub total_janks: u32,
    pub total_big_janks: u32,
    pub avg_cpu_pct: f32,
    pub peak_cpu_pct: f32,
    pub avg_cpu_temp_c: Option<f32>,
    pub peak_cpu_temp_c: Option<f32>,
    pub cpu_temp_source: SensorSource,
    pub avg_gpu_temp_c: Option<f32>,
    pub peak_gpu_temp_c: Option<f32>,
    pub gpu_temp_source: SensorSource,
    pub avg_gpu_util_pct: Option<f32>,
    pub peak_gpu_util_pct: Option<f32>,
    pub peak_gpu_clock_mhz: Option<u32>,
    pub peak_gpu_vram_mb: Option<f32>,
    pub avg_skin_temp_c: Option<f32>,
    pub peak_skin_temp_c: Option<f32>,
    pub avg_battery_temp_c: Option<f32>,
    pub peak_battery_temp_c: Option<f32>,
    pub avg_power_w: Option<f32>,
    pub peak_power_w: Option<f32>,
    pub power_source: SensorSource,
    pub charging_detected: bool,
    pub fps_per_watt: Option<f32>,
    pub avg_ram_used_mb: f32,
    pub peak_ram_used_mb: f32,
    pub peak_app_ram_mb: Option<f32>,
}


pub(super) fn round1(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}

pub(super) fn round2(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

pub(super) fn avg_opt(vals: &[f32]) -> Option<f32> {
    if vals.is_empty() {
        None
    } else {
        Some(round1(vals.iter().sum::<f32>() / vals.len() as f32))
    }
}

pub(super) fn percentile_sorted(sorted: &[f32], p: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() as f32 - 1.0) * p).round().clamp(0.0, (sorted.len() - 1) as f32) as usize;
    sorted[idx]
}


pub struct TelemetryMonitor {
    start_mono: Option<Instant>,
    prev_stats: HashMap<String, (u64, u64)>,
    core_max_mhz: HashMap<usize, u32>,
    tz_type_map: HashMap<String, String>,
    gpu_model: String,
    last_sf_ns: u64,
    prev_frame_deltas: Vec<f32>,
    cached_layer: Option<String>,
    cached_layer_pkg: String,
    tick_count: u64,
    last_app_ram_mb: Option<f32>,
    last_meta_poll: Option<Instant>,
    last_layer_poll: Option<Instant>,
    last_pss_poll: Option<Instant>,
    last_batt_level: Option<i32>,
    last_batt_temp: Option<f32>,
    last_batt_volt: Option<f32>,
    last_charging_state: ChargingState,
    last_gpu_vram_mb: Option<f32>,
    last_fg_pkg: String,
}

impl TelemetryMonitor {
    pub fn new() -> Self {
        Self {
            start_mono: None,
            prev_stats: HashMap::new(),
            core_max_mhz: HashMap::new(),
            tz_type_map: HashMap::new(),
            gpu_model: String::new(),
            last_sf_ns: 0,
            prev_frame_deltas: Vec::new(),
            cached_layer: None,
            cached_layer_pkg: String::new(),
            tick_count: 0,
            last_app_ram_mb: None,
            last_meta_poll: None,
            last_layer_poll: None,
            last_pss_poll: None,
            last_batt_level: None,
            last_batt_temp: None,
            last_batt_volt: None,
            last_charging_state: ChargingState::Unknown,
            last_gpu_vram_mb: None,
            last_fg_pkg: "unknown".into(),
        }
    }

    fn parse_cpu_grep_line(line: &str) -> Option<(usize, u32)> {
        // Supports both "/sys/devices/system/cpu/cpu3/cpufreq/scaling_cur_freq:1286400" and "3:1286400"
        let (left, val) = line.split_once(':')?;
        let khz = val.trim().parse::<u32>().ok()?;
        if let Ok(cid) = left.trim().parse::<usize>() {
            return Some((cid, khz));
        }
        let before_cpufreq = left.split("/cpufreq/").next()?;
        let id_str = before_cpufreq.rsplit("/cpu").next()?;
        let cid = id_str.parse::<usize>().ok()?;
        Some((cid, khz))
    }

    fn probe_static_hw(&mut self, adb: &AdbClient) {
        let mut init_cmd = String::new();
        if self.core_max_mhz.is_empty() {
            init_cmd.push_str(
                "echo '===MAXF==='; grep '' /sys/devices/system/cpu/cpu*/cpufreq/cpuinfo_max_freq 2>/dev/null; ",
            );
        }
        if self.tz_type_map.is_empty() {
            init_cmd.push_str(
                "echo '===TZTYPE==='; grep '' /sys/class/thermal/thermal_zone*/type 2>/dev/null; ",
            );
        }
        if self.gpu_model.is_empty() {
            init_cmd.push_str(
                "echo '===GLES==='; dumpsys SurfaceFlinger 2>/dev/null | grep -m1 'GLES:'",
            );
        }
        if init_cmd.is_empty() {
            return;
        }
        let res = adb.shell(&[&init_cmd]);
        if !res.ok {
            return;
        }
        let mut cur = "";
        for line in res.stdout.lines() {
            let trimmed = line.trim();
            if trimmed == "===MAXF===" {
                cur = "MAXF";
                continue;
            } else if trimmed == "===TZTYPE===" {
                cur = "TZTYPE";
                continue;
            } else if trimmed == "===GLES===" {
                cur = "GLES";
                continue;
            }
            match cur {
                "MAXF" => {
                    if let Some((cid, khz)) = Self::parse_cpu_grep_line(trimmed) {
                        self.core_max_mhz.insert(cid, khz / 1000);
                    }
                }
                "TZTYPE" => {
                    if let Some((dir, ztype)) = trimmed.split_once("/type:") {
                        let zt = ztype.trim();
                        if !zt.is_empty() {
                            self.tz_type_map.insert(dir.trim().to_string(), zt.to_string());
                        }
                    }
                }
                "GLES" => {
                    if let Some((_, rest)) = trimmed.split_once("GLES:") {
                        self.gpu_model = rest.trim().to_string();
                    }
                }
                _ => {}
            }
        }
    }

    pub fn select_best_layer(sf_list_stdout: &str, pkg: &str) -> Option<String> {
        if pkg.is_empty() || pkg == "unknown" {
            return None;
        }
        let mut candidates = Vec::new();
        for raw in sf_list_stdout.lines() {
            let line = raw.trim();
            if !line.contains(pkg) {
                continue;
            }
            let layer = if let Some(inner) = line.strip_prefix("RequestedLayerState{") {
                if let Some((l, _)) = inner.split_once(" parentId=") {
                    l.trim().to_string()
                } else {
                    line.to_string()
                }
            } else {
                line.to_string()
            };
            if IGNORED_LAYER_MARKERS.iter().any(|m| layer.contains(m)) {
                continue;
            }
            candidates.push(layer);
        }
        if let Some(c) = candidates.iter().find(|c| c.contains("SurfaceView") && c.contains("BLAST")) {
            return Some(c.clone());
        }
        if let Some(c) = candidates.iter().find(|c| c.contains("SurfaceView")) {
            return Some(c.clone());
        }
        candidates.into_iter().next()
    }

    fn find_best_layer(adb: &AdbClient, pkg: &str) -> Option<String> {
        let res = adb.shell(&["dumpsys", "SurfaceFlinger", "--list"]);
        if !res.ok {
            return None;
        }
        Self::select_best_layer(&res.stdout, pkg)
    }

    fn split_sections(stdout: &str) -> HashMap<String, String> {
        let mut sections = HashMap::new();
        let mut cur_key = String::new();
        let mut buf = Vec::new();
        for line in stdout.lines() {
            if line.starts_with("===") && line.ends_with("===") {
                if !cur_key.is_empty() {
                    sections.insert(std::mem::take(&mut cur_key), buf.join("\n"));
                }
                cur_key = line.trim_matches('=').to_string();
                buf.clear();
            } else {
                buf.push(line);
            }
        }
        if !cur_key.is_empty() {
            sections.insert(cur_key, buf.join("\n"));
        }
        sections
    }

    fn ingest_sf(&mut self, sf_out: &str) -> FrameLatencyStats {
        let parsed = parse_surfaceflinger_latency(sf_out, self.last_sf_ns, &self.prev_frame_deltas);
        self.last_sf_ns = parsed.newest_present_ns;
        if !parsed.frame_deltas_ms.is_empty() {
            let start = parsed.frame_deltas_ms.len().saturating_sub(3);
            self.prev_frame_deltas = parsed.frame_deltas_ms[start..].to_vec();
        }
        parsed
    }

    fn update_battery_meta(&mut self, batt_sec: &str) {
        let cs = parse_battery_charging_state(batt_sec);
        if cs != ChargingState::Unknown {
            self.last_charging_state = cs;
        }
        for (k, v) in batt_sec.lines().filter_map(|l| l.split_once(':')) {
            match k.trim() {
                "level" => if let Ok(lv) = v.trim().parse::<i32>() { self.last_batt_level = Some(lv); },
                "temperature" => if let Ok(t) = v.trim().parse::<f32>() { self.last_batt_temp = Some(round1(t / 10.0)); },
                "voltage" => if let Ok(vi) = v.trim().parse::<f32>() {
                    self.last_batt_volt = Some(if vi > 100.0 { vi / 1000.0 } else { vi });
                },
                _ => {}
            }
        }
    }

    fn poll_app_pss(&mut self, adb: &AdbClient, pkg: &str) {
        let safe_pkg = pkg.replace('\'', "");
        let pcmd = format!(
            "for p in $(ps -A -o PID,NAME 2>/dev/null | grep -E '[[:space:]]{}(:|$)' | awk '{{print $1}}'); do dumpsys meminfo -s $p 2>/dev/null | grep -m1 'TOTAL PSS:'; done",
            safe_pkg
        );
        let mres = adb.shell(&[&pcmd]);
        if !mres.ok || mres.stdout.is_empty() {
            return;
        }
        let sum_kb: u64 = mres
            .stdout
            .lines()
            .filter_map(|l| l.split_once("TOTAL PSS:")?.1.split_whitespace().next())
            .filter_map(|tok| tok.replace(',', "").parse::<u64>().ok())
            .sum();
        if sum_kb > 0 {
            self.last_app_ram_mb = Some(round1(sum_kb as f32 / 1024.0));
        }
    }

    pub fn sample(&mut self, adb: &AdbClient, override_pkg: Option<&str>) -> Option<PerfSample> {
        if self.start_mono.is_none() {
            self.start_mono = Some(Instant::now());
            self.probe_static_hw(adb);
        }
        self.tick_count += 1;

        let refresh_meta = self.last_meta_poll.is_none_or(|t| t.elapsed() >= Duration::from_millis(1500));
        let mut batch = String::from(
            "echo '===STAT==='; head -n 12 /proc/stat; \
            echo '===FREQ==='; grep '' /sys/devices/system/cpu/cpu*/cpufreq/scaling_cur_freq 2>/dev/null; \
            echo '===MEM==='; head -n 25 /proc/meminfo; \
            echo '===THERM==='; dumpsys thermalservice 2>/dev/null | head -n 140; \
            echo '===TZ==='; grep '' /sys/class/thermal/thermal_zone*/temp 2>/dev/null; \
            echo '===PWR==='; grep '' /sys/class/power_supply/battery/current_now /sys/class/power_supply/battery/voltage_now 2>/dev/null; \
            echo '===GPUU==='; grep '' /sys/class/kgsl/kgsl-3d0/gpubusy /sys/module/ged/parameters/gpu_loading /proc/mali/utilization 2>/dev/null; \
            echo '===GPUC==='; grep '' /sys/class/kgsl/kgsl-3d0/clock_mhz /sys/class/kgsl/kgsl-3d0/gpuclk /sys/class/devfreq/*kgsl*/cur_freq /sys/class/devfreq/*gpu*/cur_freq 2>/dev/null",
        );
        if refresh_meta {
            batch.push_str(
                "; echo '===BATT==='; dumpsys battery 2>/dev/null | grep -E 'AC powered:|USB powered:|Wireless powered:|status:|level:|temperature:|voltage:'; \
                echo '===GPUV==='; dumpsys gpu 2>/dev/null | grep -m1 'Global total:'; \
                echo '===FG==='; dumpsys window displays 2>/dev/null | grep -E 'mCurrentFocus|mFocusedApp' | head -n 4",
            );
        }
        if let Some(ref layer) = self.cached_layer {
            batch.push_str(&format!("; echo '===SF==='; dumpsys SurfaceFlinger --latency '{}' 2>/dev/null", layer.replace('\'', "'\\''")));
        }

        let res = adb.shell(&[&batch]);
        if !res.ok {
            return None;
        }
        if refresh_meta {
            self.last_meta_poll = Some(Instant::now());
        }

        let sections = Self::split_sections(&res.stdout);
        let sec = |k: &str| sections.get(k).map(String::as_str).unwrap_or("");

        let curr_stats = parse_proc_stat_all(sec("STAT"));
        let delta_pct = |key: &str| -> f32 {
            let (Some(&(t2, i2)), Some(&(t1, i1))) = (curr_stats.get(key), self.prev_stats.get(key)) else {
                return 0.0;
            };
            let dt = t2.saturating_sub(t1);
            if dt == 0 { 0.0 } else { round1(((1.0 - (i2.saturating_sub(i1) as f64 / dt as f64)) * 100.0).clamp(0.0, 100.0) as f32) }
        };
        let cpu_pct = delta_pct("cpu");
        let per_core_load: [f32; 8] = std::array::from_fn(|i| delta_pct(&format!("cpu{}", i)));
        self.prev_stats = curr_stats;

        let mut per_core_mhz = [0u32; 8];
        for (cid, khz) in sec("FREQ").lines().filter_map(Self::parse_cpu_grep_line) {
            if cid < 8 { per_core_mhz[cid] = khz / 1000; }
        }
        let cpu_max_mhz = per_core_mhz.into_iter().max().unwrap_or(0);
        let mut uniq_f: Vec<u32> = per_core_mhz.into_iter().filter(|&f| f > 0).collect();
        uniq_f.sort_unstable();
        uniq_f.dedup();
        let cpu_cluster_mhz = if uniq_f.is_empty() {
            "-".into()
        } else {
            let tail = &uniq_f[uniq_f.len().saturating_sub(3)..];
            format!("{} MHz", tail.iter().map(u32::to_string).collect::<Vec<_>>().join(" / "))
        };

        let mem = parse_meminfo_detailed(sec("MEM"));
        let mut mapped_tz = String::new();
        for line in sec("TZ").lines() {
            if let Some((dir, val)) = line.split_once("/temp:") {
                if let Some(ztype) = self.tz_type_map.get(dir.trim()) {
                    mapped_tz.push_str(&format!("{}={}\n", ztype, val.trim()));
                }
            } else if line.contains('=') {
                mapped_tz.push_str(line);
                mapped_tz.push('\n');
            }
        }
        let tz = parse_thermal_zones(&mapped_tz);
        let mut therm = parse_thermalservice(sec("THERM"));
        let sysfs_pwr = parse_sysfs_power(sec("PWR"));
        let gpu_util_pct = parse_gpu_utilization(sec("GPUU"));
        let gpu_clock_mhz = parse_gpu_clock_mhz(sec("GPUC"));
        if let Some(vram) = sections.get("GPUV").and_then(|s| parse_gpu_vram_mb(s)) {
            self.last_gpu_vram_mb = Some(vram);
        }

        let cpu_temp_c = therm.cpu_temp_c.or(tz.cpu_temp_c);
        let cpu_temp_source = if !therm.cpu_per_core.is_empty() {
            SensorSource::HalDirect
        } else if !tz.cpu_per_core.is_empty() {
            SensorSource::SysfsDirect
        } else if cpu_temp_c.is_some() {
            SensorSource::ClusterZone
        } else {
            SensorSource::Unavailable
        };
        let gpu_temp_c = therm.gpu_temp_c.or(tz.gpu_temp_c);
        let gpu_temp_source = if therm.gpu_temp_c.is_some() {
            SensorSource::HalDirect
        } else if tz.gpu_temp_c.is_some() {
            SensorSource::SysfsDirect
        } else {
            SensorSource::Unavailable
        };

        fn backfill<K: Ord, V>(dst: &mut BTreeMap<K, V>, src: BTreeMap<K, V>) {
            for (k, v) in src { dst.entry(k).or_insert(v); }
        }
        for (cid, t) in tz.cpu_per_core { therm.cpu_per_core.entry(cid).or_insert(t); }
        backfill(&mut therm.cpu_cluster_zones, tz.cpu_cluster_zones);
        backfill(&mut therm.gpu_per_zone, tz.gpu_per_zone);
        backfill(&mut therm.npu_per_zone, tz.npu_per_zone);
        backfill(&mut therm.extra_temps, tz.extra_temps);

        let cores: Vec<CoreMetric> = (0..8)
            .map(|i| CoreMetric {
                core_id: i,
                load_pct: per_core_load[i],
                cur_mhz: per_core_mhz[i],
                max_mhz: self.core_max_mhz.get(&i).copied().unwrap_or(0),
                temp_c: therm.cpu_per_core.get(&i).copied(),
            })
            .collect();

        if let Some(batt_sec) = sections.get("BATT") {
            self.update_battery_meta(batt_sec);
        }
        if let Some(fg_sec) = sections.get("FG") {
            let parsed_fg = parse_focused_package(fg_sec);
            if parsed_fg != "unknown" { self.last_fg_pkg = parsed_fg; }
        }
        let pkg = override_pkg
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| self.last_fg_pkg.clone());

        let mut sf_stats = FrameLatencyStats::default();
        let layer_stale = self.last_layer_poll.is_none_or(|t| t.elapsed() >= Duration::from_secs(4));
        let mut need_layer_refresh = pkg != "unknown" && (pkg != self.cached_layer_pkg || self.cached_layer.is_none() || layer_stale);
        if let Some(sf_out) = sections.get("SF") {
            if pkg == self.cached_layer_pkg {
                sf_stats = self.ingest_sf(sf_out);
            } else {
                need_layer_refresh = true;
            }
        }
        if need_layer_refresh {
            self.last_layer_poll = Some(Instant::now());
            self.cached_layer = Self::find_best_layer(adb, &pkg);
            if pkg != self.cached_layer_pkg {
                self.last_sf_ns = 0;
                self.prev_frame_deltas.clear();
            }
            self.cached_layer_pkg = pkg.clone();
            if sf_stats.fps == 0.0 {
                if let Some(ref layer) = self.cached_layer {
                    let sf_res = adb.shell(&[&format!("dumpsys SurfaceFlinger --latency '{}'", layer.replace('\'', "'\\''"))]);
                    if sf_res.ok {
                        sf_stats = self.ingest_sf(&sf_res.stdout);
                    }
                }
            }
        }

        if pkg != "unknown" && self.last_pss_poll.is_none_or(|t| t.elapsed() >= Duration::from_secs(3)) {
            self.last_pss_poll = Some(Instant::now());
            self.poll_app_pss(adb, &pkg);
        }

        let current_ma = therm.current_ma.or(sysfs_pwr.current_ma);
        let current_ma_raw = therm.current_ma_raw.or(sysfs_pwr.current_ma_raw);
        let voltage_v = therm.voltage_v.or(sysfs_pwr.voltage_v).or(self.last_batt_volt);
        let power_source = if therm.power_w.is_some() {
            SensorSource::HalDirect
        } else if sysfs_pwr.power_w.is_some() {
            SensorSource::SysfsDirect
        } else if current_ma.is_some() && voltage_v.is_some() {
            SensorSource::Calculated
        } else {
            SensorSource::Unavailable
        };
        let power_w = therm
            .power_w
            .or(sysfs_pwr.power_w)
            .or_else(|| Some(round2((current_ma? / 1000.0) * voltage_v?)));

        let elapsed = self.start_mono.unwrap().elapsed().as_secs_f64();
        Some(PerfSample {
            timestamp: (elapsed * 100.0).round() / 100.0,
            wall_time: chrono::Local::now().format("%H:%M:%S").to_string(),
            package: pkg,
            fps: sf_stats.fps,
            frame_time_ms: sf_stats.avg_frame_time_ms,
            refresh_period_ms: sf_stats.refresh_period_ms,
            frame_deltas_ms: sf_stats.frame_deltas_ms,
            missed_frame_count: sf_stats.missed_frame_count,
            jank_count: sf_stats.jank_count,
            big_jank_count: sf_stats.big_jank_count,
            cpu_pct,
            cpu_max_mhz,
            cpu_cluster_mhz,
            cpu_temp_c,
            cpu_temp_source,
            gpu_temp_c,
            gpu_temp_source,
            gpu_util_pct,
            gpu_clock_mhz,
            gpu_vram_mb: self.last_gpu_vram_mb,
            battery_temp_c: therm.battery_temp_c.or(self.last_batt_temp).or(tz.battery_temp_c),
            skin_temp_c: therm.skin_temp_c.or(tz.skin_temp_c),
            power_w,
            current_ma,
            current_ma_raw,
            voltage_v,
            power_source,
            charging_state: self.last_charging_state,
            battery_level: self.last_batt_level,
            thermal_status: therm.thermal_status,
            ram_used_mb: mem.used_mb,
            ram_total_mb: mem.total_mb,
            app_ram_mb: self.last_app_ram_mb,
            cores,
            cpu_cluster_temps: therm.cpu_cluster_zones,
            gpu_temps: therm.gpu_per_zone,
            npu_temps: therm.npu_per_zone,
            extra_temps: therm.extra_temps,
            memory: mem,
            active_layer: self.cached_layer.clone().unwrap_or_default(),
            gpu_model: self.gpu_model.clone(),
        })
    }
}

