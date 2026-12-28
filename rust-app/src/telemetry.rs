use crate::adb::{AdbClient, DeviceInfo};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

const NS_PER_SEC: f64 = 1_000_000_000.0;
const NS_PER_MS: f64 = 1_000_000.0;
const PENDING_FENCE_THRESHOLD: u64 = 9_000_000_000_000_000_000;

pub fn thermal_status_name(code: i32) -> &'static str {
    match code {
        0 => "Normal",
        1 => "Light",
        2 => "Moderate",
        3 => "Severe",
        4 => "Critical",
        5 => "Emergency",
        6 => "Shutdown",
        _ => "Unknown",
    }
}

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

fn round1(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}

fn round2(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

fn avg_opt(vals: &[f32]) -> Option<f32> {
    if vals.is_empty() {
        None
    } else {
        Some(round1(vals.iter().sum::<f32>() / vals.len() as f32))
    }
}

fn percentile_sorted(sorted: &[f32], p: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() as f32 - 1.0) * p).round().clamp(0.0, (sorted.len() - 1) as f32) as usize;
    sorted[idx]
}

pub fn parse_proc_stat_all(text: &str) -> HashMap<String, (u64, u64)> {
    let mut map = HashMap::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 5 || !parts[0].starts_with("cpu") {
            continue;
        }
        let vals: Vec<u64> = parts[1..].iter().filter_map(|s| s.parse::<u64>().ok()).collect();
        if vals.len() < 4 {
            continue;
        }
        let idle = vals[3] + vals.get(4).copied().unwrap_or(0);
        let total: u64 = vals.iter().sum();
        map.insert(parts[0].to_string(), (total, idle));
    }
    map
}

pub fn parse_meminfo_detailed(text: &str) -> MemoryBreakdown {
    let mut raw: HashMap<&str, u64> = HashMap::new();
    for line in text.lines() {
        if let Some((k, rest)) = line.split_once(':') {
            if let Some(tok) = rest.split_whitespace().next() {
                if let Ok(v) = tok.parse::<u64>() {
                    raw.insert(k.trim(), v);
                }
            }
        }
    }
    let total_kb = *raw.get("MemTotal").unwrap_or(&0);
    let avail_kb = *raw.get("MemAvailable").unwrap_or(&0);
    let free_kb = *raw.get("MemFree").unwrap_or(&0);
    let cached_kb = *raw.get("Cached").unwrap_or(&0);
    let buffers_kb = *raw.get("Buffers").unwrap_or(&0);
    let swap_total_kb = *raw.get("SwapTotal").unwrap_or(&0);
    let swap_free_kb = *raw.get("SwapFree").unwrap_or(&0);

    let used_kb = total_kb.saturating_sub(avail_kb);
    let swap_used_kb = swap_total_kb.saturating_sub(swap_free_kb);
    MemoryBreakdown {
        total_mb: round1(total_kb as f32 / 1024.0),
        used_mb: round1(used_kb as f32 / 1024.0),
        available_mb: round1(avail_kb as f32 / 1024.0),
        free_mb: round1(free_kb as f32 / 1024.0),
        cached_mb: round1(cached_kb as f32 / 1024.0),
        buffers_mb: round1(buffers_kb as f32 / 1024.0),
        swap_total_mb: round1(swap_total_kb as f32 / 1024.0),
        swap_used_mb: round1(swap_used_kb as f32 / 1024.0),
    }
}

#[derive(Default)]
pub struct ThermalZoneData {
    pub cpu_temp_c: Option<f32>,
    pub gpu_temp_c: Option<f32>,
    pub skin_temp_c: Option<f32>,
    pub battery_temp_c: Option<f32>,
    pub cpu_per_core: HashMap<usize, f32>,
    pub cpu_cluster_zones: BTreeMap<String, f32>,
    pub gpu_per_zone: BTreeMap<String, f32>,
    pub npu_per_zone: BTreeMap<String, f32>,
    pub extra_temps: BTreeMap<String, f32>,
}

fn is_cpu_zone_name(lt: &str) -> bool {
    lt.starts_with("cpu")
        || lt.starts_with("cpuss")
        || lt.contains("mtktscpu")
        || lt == "soc_max"
        || lt.starts_with("ts_cpu")
        || lt.contains("big_core")
        || lt.contains("little_core")
        || lt == "big"
        || lt == "mid"
        || lt == "little"
        || lt.starts_with("big_")
        || lt.starts_with("mid_")
        || lt.starts_with("little_")
        || lt.starts_with("tmu_cpu")
        || lt.starts_with("cluster")
}

/// Extracts an explicit CPU core index (0..7) ONLY when the thermal zone name clearly identifies
/// an individual core (e.g. "cpu0", "cpu-0-0", "cpu7-usr", "cpu_core3"). Never fabricates mappings
/// for aggregate cluster sensors like "cpuss-0", "mtktscpu", "big", or "soc_max".
fn extract_explicit_cpu_core_id(lt: &str) -> Option<usize> {
    if lt.starts_with("cpuss") || lt.contains("mtktscpu") || lt == "soc_max" || lt.starts_with("cluster") {
        return None;
    }
    let rest = lt
        .strip_prefix("cpu_core")
        .or_else(|| lt.strip_prefix("cpu-"))
        .or_else(|| lt.strip_prefix("cpu_"))
        .or_else(|| lt.strip_prefix("cpu"))?;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    let cid = digits.parse::<usize>().ok()?;
    if cid < 8 {
        Some(cid)
    } else {
        None
    }
}

fn is_gpu_zone_name(lt: &str) -> bool {
    lt.starts_with("gpu")
        || lt.starts_with("gpuss")
        || lt.contains("mtktsgpu")
        || lt.contains("mali")
        || lt.contains("adreno")
        || lt == "g3d"
        || lt.starts_with("g3d_")
        || lt.starts_with("tmu_gpu")
}

fn is_npu_zone_name(lt: &str) -> bool {
    lt.starts_with("nsp")
        || lt.starts_with("npu")
        || lt.contains("nsphmx")
        || lt.contains("nsphvx")
        || lt.starts_with("mdla")
        || lt.starts_with("apu")
        || lt.starts_with("tpu")
}

fn is_skin_zone_name(lt: &str) -> bool {
    lt == "skin"
        || lt.starts_with("skin-")
        || lt.contains("skin-msm")
        || lt.contains("virtual-skin")
        || lt.contains("mtktsap")
        || lt.contains("mtktsabb")
        || lt.contains("mtktsbts")
        || lt == "ap_ntc"
        || lt.contains("quiet-therm")
        || lt.contains("quiet_therm")
        || lt.contains("xo-therm")
        || lt.contains("board_therm")
        || lt.contains("disp_therm")
        || lt.starts_with("shell_front")
        || lt.starts_with("shell_back")
}

fn is_battery_zone_name(lt: &str) -> bool {
    lt == "battery" || lt == "batt" || lt.starts_with("batt-") || lt.starts_with("battery_")
}

/// Supports Qualcomm Snapdragon, MediaTek Dimensity/Helio, Samsung Exynos, and Google Tensor
/// thermal_zone naming conventions. Never fabricates fake per-core temperatures from cluster zones.
pub fn parse_thermal_zones(text: &str) -> ThermalZoneData {
    let mut cpu_zones: Vec<(String, f32)> = Vec::new();
    let mut cpu_per_core: HashMap<usize, f32> = HashMap::new();
    let mut cpu_cluster_zones: BTreeMap<String, f32> = BTreeMap::new();
    let mut gpu_zones: BTreeMap<String, f32> = BTreeMap::new();
    let mut npu_zones: BTreeMap<String, f32> = BTreeMap::new();
    let mut extra: BTreeMap<String, f32> = BTreeMap::new();
    let mut modem_vals: Vec<f32> = Vec::new();
    let mut skin_fallback: Option<f32> = None;
    let mut batt_fallback: Option<f32> = None;

    for line in text.lines() {
        let Some((ztype, raw_v)) = line.split_once('=') else { continue };
        let Ok(num) = raw_v.trim().parse::<f32>() else { continue };
        let temp_c = if num.abs() > 200.0 {
            round1(num / 1000.0)
        } else {
            round1(num)
        };
        if temp_c <= 0.0 || temp_c > 130.0 {
            continue;
        }
        let lt = ztype.trim().to_lowercase();
        if is_cpu_zone_name(&lt) {
            cpu_zones.push((lt.clone(), temp_c));
            if let Some(cid) = extract_explicit_cpu_core_id(&lt) {
                cpu_per_core
                    .entry(cid)
                    .and_modify(|v| *v = v.max(temp_c))
                    .or_insert(temp_c);
            } else {
                let label = ztype.trim().to_uppercase();
                cpu_cluster_zones
                    .entry(label)
                    .and_modify(|v| *v = v.max(temp_c))
                    .or_insert(temp_c);
            }
        } else if is_gpu_zone_name(&lt) {
            if let Some(rest) = lt.strip_prefix("gpu-") {
                if rest.chars().all(|c| c.is_ascii_digit()) && !rest.is_empty() {
                    gpu_zones.insert(format!("GPU{}", rest), temp_c);
                    continue;
                }
            }
            let digits: String = lt.chars().filter(|c| c.is_ascii_digit()).collect();
            let k = if !digits.is_empty() && digits.len() <= 2 {
                format!("GPU{}", digits)
            } else {
                format!("GPU{}", gpu_zones.len())
            };
            gpu_zones.insert(k, temp_c);
        } else if is_npu_zone_name(&lt) {
            npu_zones.insert(ztype.trim().to_uppercase().replace('-', ""), temp_c);
        } else if is_battery_zone_name(&lt) {
            batt_fallback = Some(batt_fallback.map_or(temp_c, |v| v.max(temp_c)));
        } else if is_skin_zone_name(&lt) {
            skin_fallback = Some(skin_fallback.map_or(temp_c, |v| v.max(temp_c)));
        } else if lt.starts_with("ddr") || lt.starts_with("dram") {
            let cur = extra.get("DDR").copied().unwrap_or(0.0);
            extra.insert("DDR".into(), cur.max(temp_c));
        } else if lt.starts_with("mdmss") || lt.starts_with("mtktsmd") || lt.contains("modem") {
            modem_vals.push(temp_c);
        } else if lt == "video" {
            extra.insert("Video".into(), temp_c);
        } else if lt.starts_with("camera-0") || lt.starts_with("cam_") {
            extra.insert("Cam".into(), temp_c);
        }
    }

    if let Some(max_m) = modem_vals.into_iter().reduce(f32::max) {
        extra.insert("Modem".into(), round1(max_m));
    }

    ThermalZoneData {
        cpu_temp_c: cpu_zones.iter().map(|(_, v)| *v).reduce(f32::max).map(round1),
        gpu_temp_c: gpu_zones.values().copied().reduce(f32::max).map(round1),
        skin_temp_c: skin_fallback,
        battery_temp_c: batt_fallback,
        cpu_per_core,
        cpu_cluster_zones,
        gpu_per_zone: gpu_zones,
        npu_per_zone: npu_zones,
        extra_temps: extra,
    }
}

#[derive(Default)]
pub struct ThermalServiceData {
    pub cpu_temp_c: Option<f32>,
    pub gpu_temp_c: Option<f32>,
    pub cpu_per_core: HashMap<usize, f32>,
    pub cpu_cluster_zones: BTreeMap<String, f32>,
    pub gpu_per_zone: BTreeMap<String, f32>,
    pub npu_per_zone: BTreeMap<String, f32>,
    pub extra_temps: BTreeMap<String, f32>,
    pub battery_temp_c: Option<f32>,
    pub skin_temp_c: Option<f32>,
    pub power_w: Option<f32>,
    pub current_ma: Option<f32>,
    pub current_ma_raw: Option<f32>,
    pub voltage_v: Option<f32>,
    pub thermal_status: i32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct NormalizedPower {
    pub current_ma: Option<f32>,
    pub current_ma_raw: Option<f32>,
    pub voltage_v: Option<f32>,
    pub power_w: Option<f32>,
}

/// Normalizes battery current & voltage across Snapdragon/MediaTek/Exynos/Tensor conventions.
/// Preserves signed `current_ma_raw` (for direction inspection) alongside magnitude `current_ma`.
/// - Current: values with |c| > 10_000.0 are treated as uA and divided by 1000.0 to get mA.
/// - Voltage: > 100_000.0 -> uV (/ 1e6), > 100.0 -> mV (/ 1e3), else already V.
/// - Power: W = (|mA| / 1000.0) * V.
pub fn normalize_battery_power(
    raw_current: Option<f32>,
    raw_voltage: Option<f32>,
) -> NormalizedPower {
    let (current_ma, current_ma_raw) = match raw_current {
        Some(c) if c.is_finite() && c != 0.0 => {
            let signed_ma = if c.abs() > 10_000.0 { c / 1000.0 } else { c };
            (Some(round1(signed_ma.abs())), Some(round1(signed_ma)))
        }
        _ => (None, None),
    };

    let voltage_v = raw_voltage.and_then(|v| {
        if !v.is_finite() || v <= 0.0 {
            return None;
        }
        let volts = if v > 100_000.0 {
            v / 1_000_000.0
        } else if v > 100.0 {
            v / 1000.0
        } else {
            v
        };
        if (2.0..=15.0).contains(&volts) {
            Some((volts * 1000.0).round() / 1000.0)
        } else {
            None
        }
    });

    let power_w = match (current_ma, voltage_v) {
        (Some(ma), Some(v)) => Some(round2((ma / 1000.0) * v)),
        _ => None,
    };

    NormalizedPower {
        current_ma,
        current_ma_raw,
        voltage_v,
        power_w,
    }
}

pub fn parse_sysfs_power(text: &str) -> NormalizedPower {
    let mut raw_cur: Option<f32> = None;
    let mut raw_volt: Option<f32> = None;
    for line in text.lines() {
        let Some((path, val)) = line.split_once(':') else { continue };
        let Ok(num) = val.trim().parse::<f32>() else { continue };
        if path.ends_with("current_now") {
            raw_cur = Some(num);
        } else if path.ends_with("voltage_now") {
            raw_volt = Some(num);
        }
    }
    normalize_battery_power(raw_cur, raw_volt)
}

/// Gracefully parses GPU clock frequency (MHz) from Qualcomm kgsl / devfreq sysfs nodes.
/// Handles Hz (> 10_000_000), kHz (> 10_000), and MHz. Returns `None` when denied/unavailable.
pub fn parse_gpu_clock_mhz(text: &str) -> Option<u32> {
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (_, val) = trimmed.split_once(':').unwrap_or(("", trimmed));
        let val = val.trim();
        if val.is_empty() || val.to_lowercase().contains("denied") || val.to_lowercase().contains("no such") {
            continue;
        }
        if let Some(tok) = val.split_whitespace().next() {
            if let Ok(raw) = tok.parse::<u64>() {
                let mhz = if raw > 10_000_000 {
                    (raw / 1_000_000) as u32
                } else if raw > 10_000 {
                    (raw / 1_000) as u32
                } else {
                    raw as u32
                };
                if (50..=3000).contains(&mhz) {
                    return Some(mhz);
                }
            }
        }
    }
    None
}

/// Parses live global GPU VRAM allocation (MB) from `dumpsys gpu` (`Global total: <bytes>`).
pub fn parse_gpu_vram_mb(text: &str) -> Option<f32> {
    for line in text.lines() {
        if let Some((_, rest)) = line.split_once("Global total:") {
            if let Some(tok) = rest.split_whitespace().next() {
                if let Ok(bytes) = tok.parse::<u64>() {
                    if bytes > 0 {
                        return Some(round1(bytes as f32 / (1024.0 * 1024.0)));
                    }
                }
            }
        }
    }
    None
}

/// Gracefully parses GPU utilization across Qualcomm (kgsl gpubusy), MediaTek (ged gpu_loading), and Mali.
/// Returns `None` when permission is denied or unavailable instead of reporting a misleading `0.0`.
pub fn parse_gpu_utilization(text: &str) -> Option<f32> {
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (path, val) = trimmed.split_once(':').unwrap_or(("", trimmed));
        let val = val.trim();
        if val.is_empty() || val.to_lowercase().contains("denied") || val.to_lowercase().contains("no such") {
            continue;
        }
        if path.contains("gpubusy") {
            let nums: Vec<f64> = val
                .split_whitespace()
                .filter_map(|t| t.parse::<f64>().ok())
                .collect();
            if nums.len() >= 2 && nums[1] > 0.0 {
                return Some(round1(((nums[0] / nums[1]) * 100.0).clamp(0.0, 100.0) as f32));
            }
        } else if path.contains("gpu_loading") || path.contains("mali") {
            if let Some(tok) = val.split_whitespace().next() {
                if let Ok(v) = tok.trim_end_matches('%').parse::<f32>() {
                    if (0.0..=100.0).contains(&v) {
                        return Some(round1(v));
                    }
                }
            }
        }
    }
    None
}

pub fn parse_thermalservice(text: &str) -> ThermalServiceData {
    let mut data = ThermalServiceData::default();
    let mut cpu_max_any: Option<f32> = None;
    let mut ibat_raw: Option<f32> = None;
    let mut vbat_v: Option<f32> = None;
    let mut in_live_hal = false;
    let mut saw_cooling_section = false;

    for line in text.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("Thermal Status:") {
            if let Ok(code) = rest.trim().parse::<i32>() {
                data.thermal_status = code;
            }
            continue;
        }
        if l.starts_with("Current temperatures from HAL:") {
            // Discard stale `Cached temperatures:` entries and switch strictly to live HAL readings
            in_live_hal = true;
            saw_cooling_section = false;
            data.cpu_per_core.clear();
            data.cpu_cluster_zones.clear();
            data.gpu_per_zone.clear();
            data.npu_per_zone.clear();
            data.extra_temps.clear();
            data.battery_temp_c = None;
            data.skin_temp_c = None;
            cpu_max_any = None;
            ibat_raw = None;
            vbat_v = None;
            continue;
        }
        if l.starts_with("Current cooling devices") || l.starts_with("Temperature thresholds") {
            saw_cooling_section = true;
            continue;
        }
        if saw_cooling_section {
            continue;
        }
        if let Some(inner) = l.strip_prefix("Temperature{") {
            // If we haven't entered live HAL yet, we still allow fallback for devices/tests without the header;
            // once `Current temperatures from HAL:` appears, stale cached entries are cleared above.
            let _ = in_live_hal;
            let mut val: Option<f32> = None;
            let mut name: Option<&str> = None;
            for part in inner.trim_end_matches('}').split(',') {
                let p = part.trim();
                if let Some(v) = p.strip_prefix("mValue=") {
                    val = v.parse::<f32>().ok();
                } else if let Some(n) = p.strip_prefix("mName=") {
                    name = Some(n.trim());
                }
            }
            if let (Some(v), Some(n)) = (val, name) {
                if !v.is_finite() {
                    continue;
                }
                let ln = n.to_lowercase();
                if ln == "ibat" {
                    ibat_raw = Some(v);
                    continue;
                } else if ln == "vbat" {
                    vbat_v = Some(v);
                    continue;
                }
                let temp_c = if v.abs() > 200.0 { round1(v / 1000.0) } else { round1(v) };
                if temp_c <= 0.0 || temp_c > 130.0 {
                    continue;
                }

                if is_cpu_zone_name(&ln) {
                    cpu_max_any = Some(cpu_max_any.map_or(temp_c, |m| m.max(temp_c)));
                    if let Some(cid) = extract_explicit_cpu_core_id(&ln) {
                        data.cpu_per_core.insert(cid, temp_c);
                    } else {
                        let label = n.to_uppercase();
                        data.cpu_cluster_zones
                            .entry(label)
                            .and_modify(|v| *v = v.max(temp_c))
                            .or_insert(temp_c);
                    }
                } else if is_gpu_zone_name(&ln) {
                    data.gpu_per_zone.insert(n.to_uppercase(), temp_c);
                } else if is_npu_zone_name(&ln) {
                    data.npu_per_zone.insert(n.to_uppercase().replace('-', ""), temp_c);
                } else if is_battery_zone_name(&ln) {
                    data.battery_temp_c = Some(temp_c);
                } else if is_skin_zone_name(&ln) {
                    data.skin_temp_c = Some(data.skin_temp_c.map_or(temp_c, |m| m.max(temp_c)));
                } else if ln.starts_with("ddr") || ln.starts_with("dram") {
                    let cur = data.extra_temps.get("DDR").copied().unwrap_or(0.0);
                    data.extra_temps.insert("DDR".into(), cur.max(temp_c));
                } else if ln.contains("modem") || ln.starts_with("mdmss") || ln.starts_with("mtktsmd") {
                    let cur = data.extra_temps.get("Modem").copied().unwrap_or(0.0);
                    data.extra_temps.insert("Modem".into(), cur.max(temp_c));
                } else if ln == "video" {
                    data.extra_temps.insert("Video".into(), temp_c);
                } else if ln.starts_with("camera") || ln.starts_with("cam_") {
                    data.extra_temps.insert("Cam".into(), temp_c);
                }
            }
        }
    }

    data.cpu_temp_c = data
        .cpu_per_core
        .values()
        .copied()
        .reduce(f32::max)
        .or(cpu_max_any);
    data.gpu_temp_c = data.gpu_per_zone.values().copied().reduce(f32::max);

    // thermalservice `ibat` is usually reported in Amperes (e.g. -0.45A or 0.45A), occasionally mA or uA.
    // Preserve sign when scaling A -> mA so direction is not lost.
    let ibat_signed_ma_or_ua = ibat_raw.map(|raw| {
        if raw.abs() > 0.0 && raw.abs() < 25.0 {
            raw * 1000.0
        } else {
            raw
        }
    });
    let np = normalize_battery_power(ibat_signed_ma_or_ua, vbat_v);
    data.current_ma = np.current_ma;
    data.current_ma_raw = np.current_ma_raw;
    data.voltage_v = np.voltage_v;
    data.power_w = np.power_w;
    data
}

const IGNORED_OVERLAY_PACKAGES: &[&str] = &[
    "com.miui.securitycenter",
    "com.android.systemui",
    "com.xiaomi.joyose",
    "com.miui.freeform",
];

const IGNORED_LAYER_MARKERS: &[&str] = &[
    "com.miui.securitycenter",
    "com.android.systemui",
    "NotificationShade",
    "StatusBar",
    "NavigationBar",
    "GameBooster",
    "GameTurbo",
    "gamebooster",
    "gameturbo",
    "ScreenDecor",
    "InputMethod",
    "Wallpaper",
    "miui.freeform",
    "PopupWindow",
    "Toast",
    "DimLayer",
    "ColorFade",
    "Background for",
    "ActivityRecord",
    "InputSink",
    "Bounds for",
];

fn is_ignored_overlay_window(inside: &str, pkg: &str) -> bool {
    if IGNORED_OVERLAY_PACKAGES.contains(&pkg) {
        return true;
    }
    let low = inside.to_lowercase();
    [
        "notificationshade",
        "statusbar",
        "navigationbar",
        "gamebooster",
        "gameturbo",
        "inputmethod",
        "screendecor",
        "popupwindow",
        "toast",
    ]
    .iter()
    .any(|m| low.contains(m))
}

pub fn parse_focused_package(text: &str) -> String {
    let mut fallback_overlay: Option<String> = None;
    for marker in ["mCurrentFocus=Window{", "mFocusedApp=ActivityRecord{"] {
        for line in text.lines() {
            if let Some(idx) = line.find(marker) {
                let slice = &line[idx + marker.len()..];
                if let Some(end) = slice.find('}') {
                    let inside = &slice[..end];
                    for tok in inside.split_whitespace() {
                        if let Some((pkg, _)) = tok.split_once('/') {
                            if pkg.contains('.') && !pkg.contains(':') {
                                if is_ignored_overlay_window(inside, pkg) {
                                    if fallback_overlay.is_none() {
                                        fallback_overlay = Some(pkg.to_string());
                                    }
                                } else {
                                    return pkg.to_string();
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    fallback_overlay.unwrap_or_else(|| "unknown".into())
}

#[allow(dead_code)]
pub fn parse_multiproc_meminfo(text: &str, pkg: &str) -> Option<f32> {
    if pkg.is_empty() || pkg == "unknown" {
        return None;
    }
    let mut in_section = false;
    let mut total_kb: u64 = 0;
    let mut seen_pids: HashSet<String> = HashSet::new();
    let prefix = format!("{}:", pkg);

    for raw in text.lines() {
        if raw.contains("Total PSS by process:") {
            in_section = true;
            continue;
        }
        if in_section {
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.contains("Total PSS by") {
                break;
            }
            if let Some((kb_part, rest)) = trimmed.split_once("K:") {
                let mut parts = rest.split_whitespace();
                let Some(proc_name) = parts.next() else { continue };
                if proc_name == pkg || proc_name.starts_with(&prefix) {
                    let pid = rest
                        .split("(pid ")
                        .nth(1)
                        .and_then(|s| s.split(|c: char| !c.is_ascii_digit()).next())
                        .unwrap_or(proc_name)
                        .to_string();
                    if seen_pids.insert(pid) {
                        if let Ok(kb) = kb_part.replace(',', "").trim().parse::<u64>() {
                            total_kb += kb;
                        }
                    }
                }
            }
        }
    }
    if total_kb > 0 {
        Some(round1(total_kb as f32 / 1024.0))
    } else {
        None
    }
}

#[derive(Debug, Clone, Default)]
pub struct FrameLatencyStats {
    pub fps: f32,
    pub avg_frame_time_ms: f32,
    pub refresh_period_ms: f32,
    pub frame_deltas_ms: Vec<f32>,
    pub missed_frame_count: u32,
    pub jank_count: u32,
    pub big_jank_count: u32,
    pub newest_present_ns: u64,
}

fn median_of_slice(vals: &[f64]) -> f64 {
    if vals.is_empty() {
        return 0.0;
    }
    let mut tmp: Vec<f64> = vals.to_vec();
    tmp.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    tmp[tmp.len() / 2]
}

/// Parses `dumpsys SurfaceFlinger --latency <layer>` returning:
/// - Raw individual frame deltas (`frame_deltas_ms`) for true per-frame 1% Low / P99 computation.
/// - Display refresh period from line 0 (`refresh_period_ms`).
/// - Refresh-rate-aware + local-cadence-aware 3-tier frame pacing classification:
///   * Missed Deadline: `ft > max(refresh_ms, prev3_median) * 1.5` (catches 120Hz dropped VSync without falsely flagging locked 60fps on 120Hz)
///   * Stutter (Jank): `ft > max(refresh_ms, prev3_median) * 2.0` (catches 20ms frame at 120fps, 33.4ms at 60fps)
///   * Severe Stutter (Big Jank): `ft > max(refresh_ms, prev3_median) * 3.0` OR `ft > 50.0ms`
pub fn parse_surfaceflinger_latency(
    text: &str,
    last_present_ns: u64,
    prev_tail_deltas: &[f32],
) -> FrameLatencyStats {
    let lines: Vec<&str> = text.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
    if lines.len() < 2 {
        return FrameLatencyStats {
            newest_present_ns: last_present_ns,
            ..Default::default()
        };
    }

    // Line 0 is the display refresh period in nanoseconds (e.g. 8333333 for 120Hz, 16666666 for 60Hz)
    let refresh_period_ms = lines[0]
        .split_whitespace()
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&ns| (3_000_000..=50_000_000).contains(&ns))
        .map(|ns| ns as f64 / NS_PER_MS)
        .unwrap_or(16.667);

    let mut ts: Vec<u64> = Vec::new();
    for line in &lines[1..] {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 3 {
            continue;
        }
        if let Ok(p) = cols[1].parse::<u64>() {
            if p > 0 && p < PENDING_FENCE_THRESHOLD {
                ts.push(p);
            }
        }
    }
    if ts.is_empty() {
        return FrameLatencyStats {
            refresh_period_ms: round2(refresh_period_ms as f32),
            newest_present_ns: last_present_ns,
            ..Default::default()
        };
    }
    ts.sort_unstable();
    let newest = *ts.last().unwrap();

    let series: Vec<u64> = if last_present_ns > 0 {
        let new_frames: Vec<u64> = ts.iter().copied().filter(|&t| t > last_present_ns).collect();
        if new_frames.is_empty() {
            return FrameLatencyStats {
                refresh_period_ms: round2(refresh_period_ms as f32),
                newest_present_ns: newest,
                ..Default::default()
            };
        }
        if let Some(&anchor) = ts.iter().rev().find(|&&t| t <= last_present_ns) {
            let mut s = Vec::with_capacity(new_frames.len() + 1);
            s.push(anchor);
            s.extend(new_frames);
            s
        } else {
            new_frames
        }
    } else {
        let cutoff = newest.saturating_sub(1_000_000_000);
        let win: Vec<u64> = ts.iter().copied().filter(|&t| t >= cutoff).collect();
        if win.len() >= 2 {
            win
        } else {
            ts[ts.len().saturating_sub(10)..].to_vec()
        }
    };

    if series.len() < 2 {
        return FrameLatencyStats {
            refresh_period_ms: round2(refresh_period_ms as f32),
            newest_present_ns: newest,
            ..Default::default()
        };
    }

    let mut active_deltas: Vec<f64> = Vec::new();
    for w in series.windows(2) {
        let d_ms = (w[1].saturating_sub(w[0])) as f64 / NS_PER_MS;
        if d_ms > 0.5 && d_ms < 500.0 {
            active_deltas.push(d_ms);
        }
    }
    if active_deltas.is_empty() {
        return FrameLatencyStats {
            refresh_period_ms: round2(refresh_period_ms as f32),
            newest_present_ns: newest,
            ..Default::default()
        };
    }

    let span_sec = (series.last().unwrap().saturating_sub(series[0])) as f64 / NS_PER_SEC;
    let fps = if span_sec > 0.05 {
        round1(((series.len() - 1) as f64 / span_sec).min(240.0) as f32)
    } else {
        0.0
    };
    let avg_ft = round2((active_deltas.iter().sum::<f64>() / active_deltas.len() as f64) as f32);

    // Build rolling 3-frame median baseline seeded from previous tick's tail deltas
    let mut history: Vec<f64> = prev_tail_deltas
        .iter()
        .rev()
        .take(3)
        .rev()
        .map(|&v| v as f64)
        .collect();
    if history.is_empty() {
        let tick_med = median_of_slice(&active_deltas).clamp(refresh_period_ms, 50.0);
        history.push(tick_med);
    }

    let mut missed: u32 = 0;
    let mut janks: u32 = 0;
    let mut big_janks: u32 = 0;
    for &d in &active_deltas {
        let prev_med = median_of_slice(&history[history.len().saturating_sub(3)..]);
        let cadence = prev_med.max(refresh_period_ms).clamp(refresh_period_ms, 50.0);
        if d > cadence * 3.0 || d > 50.0 {
            big_janks += 1;
            janks += 1;
            missed += 1;
        } else if d > cadence * 2.0 {
            janks += 1;
            missed += 1;
        } else if d > cadence * 1.5 {
            missed += 1;
        }
        history.push(d);
    }

    FrameLatencyStats {
        fps,
        avg_frame_time_ms: avg_ft,
        refresh_period_ms: round2(refresh_period_ms as f32),
        frame_deltas_ms: active_deltas.into_iter().map(|d| round2(d as f32)).collect(),
        missed_frame_count: missed,
        jank_count: janks,
        big_jank_count: big_janks,
        newest_present_ns: newest,
    }
}

pub fn compute_summary(samples: &[PerfSample]) -> SessionSummary {
    if samples.is_empty() {
        return SessionSummary::default();
    }

    // Collect all individual raw frame deltas across the session for true per-frame 1% Low / 0.1% Low / P95 / P99
    let mut raw_frames: Vec<f32> = Vec::new();
    for s in samples {
        for &d in &s.frame_deltas_ms {
            if d > 0.5 && d < 500.0 {
                raw_frames.push(d);
            }
        }
    }
    let total_frames = raw_frames.len();
    let per_frame_stats = total_frames >= 5;

    let display_refresh_hz = samples
        .iter()
        .rev()
        .find(|s| s.refresh_period_ms > 2.0)
        .map(|s| round1(1000.0 / s.refresh_period_ms))
        .unwrap_or(0.0);

    let fps_vals: Vec<f32> = samples.iter().map(|s| s.fps).filter(|&f| f > 0.0).collect();
    let (avg_fps, min_fps, max_fps, fallback_low1, fallback_low01, stddev, pct_120, pct_90, pct_60, pct_low) =
        if !fps_vals.is_empty() {
            let n = fps_vals.len();
            let mut sorted = fps_vals.clone();
            sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let low1_n = ((n as f32 * 0.01).ceil() as usize).max(1);
            let low01_n = ((n as f32 * 0.001).ceil() as usize).max(1);
            let low1 = round1(sorted[..low1_n].iter().sum::<f32>() / low1_n as f32);
            let low01 = round1(sorted[..low01_n].iter().sum::<f32>() / low01_n as f32);
            let avg = round1(fps_vals.iter().sum::<f32>() / n as f32);
            let var = fps_vals.iter().map(|&x| (x - avg).powi(2)).sum::<f32>() / n as f32;
            let p120 = round1(fps_vals.iter().filter(|&&x| x >= 110.0).count() as f32 * 100.0 / n as f32);
            let p90 = round1(fps_vals.iter().filter(|&&x| (80.0..110.0).contains(&x)).count() as f32 * 100.0 / n as f32);
            let p60 = round1(fps_vals.iter().filter(|&&x| (55.0..80.0).contains(&x)).count() as f32 * 100.0 / n as f32);
            let plow = round1(fps_vals.iter().filter(|&&x| x < 55.0).count() as f32 * 100.0 / n as f32);
            (avg, round1(sorted[0]), round1(*sorted.last().unwrap()), low1, low01, round1(var.sqrt()), p120, p90, p60, plow)
        } else {
            (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0)
        };

    // True per-frame 1% Low, 0.1% Low, Avg FT, P95, P99 (CapFrameX / PresentMon definition:
    // 1% Low FPS = 1000 / mean(slowest 1% individual frame times)).
    let (low_1pct, low_01pct, avg_ft, p95_ft, p99_ft) = if per_frame_stats {
        raw_frames.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let n = raw_frames.len();
        let mean_ft = raw_frames.iter().map(|&x| x as f64).sum::<f64>() / n as f64;
        let low1_cnt = ((n as f64 * 0.01).ceil() as usize).max(1).min(n);
        let low01_cnt = ((n as f64 * 0.001).ceil() as usize).max(1).min(n);
        let worst1_mean = raw_frames[n - low1_cnt..].iter().map(|&x| x as f64).sum::<f64>() / low1_cnt as f64;
        let worst01_mean = raw_frames[n - low01_cnt..].iter().map(|&x| x as f64).sum::<f64>() / low01_cnt as f64;
        let l1 = if worst1_mean > 0.0 { round1((1000.0 / worst1_mean) as f32) } else { 0.0 };
        let l01 = if worst01_mean > 0.0 { round1((1000.0 / worst01_mean) as f32) } else { 0.0 };
        let p95 = round2(percentile_sorted(&raw_frames, 0.95));
        let p99 = round2(percentile_sorted(&raw_frames, 0.99));
        (l1, l01, round2(mean_ft as f32), p95, p99)
    } else {
        let mut ft_vals: Vec<f32> = samples.iter().map(|s| s.frame_time_ms).filter(|&x| x > 0.0).collect();
        ft_vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let aft = if ft_vals.is_empty() {
            0.0
        } else {
            round2(ft_vals.iter().sum::<f32>() / ft_vals.len() as f32)
        };
        (
            fallback_low1,
            fallback_low01,
            aft,
            round2(percentile_sorted(&ft_vals, 0.95)),
            round2(percentile_sorted(&ft_vals, 0.99)),
        )
    };

    let powers: Vec<f32> = samples.iter().filter_map(|s| s.power_w).collect();
    let avg_power = if powers.is_empty() {
        None
    } else {
        Some(round2(powers.iter().sum::<f32>() / powers.len() as f32))
    };
    let charging_detected = samples.iter().any(|s| s.charging_state.is_external_power());
    let fps_per_watt = match (avg_fps > 0.0, avg_power) {
        (true, Some(w)) if w > 0.05 => Some(round1(avg_fps / w)),
        _ => None,
    };

    let cpu_temps: Vec<f32> = samples.iter().filter_map(|s| s.cpu_temp_c).collect();
    let gpu_temps: Vec<f32> = samples.iter().filter_map(|s| s.gpu_temp_c).collect();
    let gpu_utils: Vec<f32> = samples.iter().filter_map(|s| s.gpu_util_pct).collect();
    let peak_gpu_clock_mhz = samples.iter().filter_map(|s| s.gpu_clock_mhz).max();
    let peak_gpu_vram_mb = samples.iter().filter_map(|s| s.gpu_vram_mb).reduce(f32::max);
    let skin_temps: Vec<f32> = samples.iter().filter_map(|s| s.skin_temp_c).collect();
    let batt_temps: Vec<f32> = samples.iter().filter_map(|s| s.battery_temp_c).collect();

    let cpu_temp_source = samples
        .iter()
        .rev()
        .find(|s| s.cpu_temp_source != SensorSource::Unavailable)
        .map(|s| s.cpu_temp_source)
        .unwrap_or(SensorSource::Unavailable);
    let gpu_temp_source = samples
        .iter()
        .rev()
        .find(|s| s.gpu_temp_source != SensorSource::Unavailable)
        .map(|s| s.gpu_temp_source)
        .unwrap_or(SensorSource::Unavailable);
    let power_source = samples
        .iter()
        .rev()
        .find(|s| s.power_source != SensorSource::Unavailable)
        .map(|s| s.power_source)
        .unwrap_or(SensorSource::Unavailable);

    let mut pkg_counts: HashMap<&str, usize> = HashMap::new();
    for s in samples {
        if !s.package.is_empty() && s.package != "unknown" {
            *pkg_counts.entry(s.package.as_str()).or_insert(0) += 1;
        }
    }
    let top_pkg = pkg_counts
        .into_iter()
        .max_by_key(|(_, c)| *c)
        .map(|(p, _)| p.to_string())
        .unwrap_or_else(|| samples.last().unwrap().package.clone());

    SessionSummary {
        duration_sec: ((samples.last().unwrap().timestamp - samples[0].timestamp) * 10.0).round() / 10.0,
        package: top_pkg,
        samples_count: samples.len(),
        total_frames,
        display_refresh_hz,
        avg_fps,
        min_fps,
        max_fps,
        low_1pct_fps: low_1pct,
        low_01pct_fps: low_01pct,
        per_frame_stats,
        fps_stddev: stddev,
        pct_120,
        pct_90,
        pct_60,
        pct_low,
        avg_frame_time_ms: avg_ft,
        p95_frame_time_ms: p95_ft,
        p99_frame_time_ms: p99_ft,
        total_missed_frames: samples.iter().map(|s| s.missed_frame_count).sum(),
        total_janks: samples.iter().map(|s| s.jank_count).sum(),
        total_big_janks: samples.iter().map(|s| s.big_jank_count).sum(),
        avg_cpu_pct: round1(samples.iter().map(|s| s.cpu_pct).sum::<f32>() / samples.len() as f32),
        peak_cpu_pct: round1(samples.iter().map(|s| s.cpu_pct).fold(0.0f32, f32::max)),
        avg_cpu_temp_c: avg_opt(&cpu_temps),
        peak_cpu_temp_c: cpu_temps.into_iter().reduce(f32::max),
        cpu_temp_source,
        avg_gpu_temp_c: avg_opt(&gpu_temps),
        peak_gpu_temp_c: gpu_temps.into_iter().reduce(f32::max),
        gpu_temp_source,
        avg_gpu_util_pct: avg_opt(&gpu_utils),
        peak_gpu_util_pct: gpu_utils.into_iter().reduce(f32::max),
        peak_gpu_clock_mhz,
        peak_gpu_vram_mb,
        avg_skin_temp_c: avg_opt(&skin_temps),
        peak_skin_temp_c: skin_temps.into_iter().reduce(f32::max),
        avg_battery_temp_c: avg_opt(&batt_temps),
        peak_battery_temp_c: batt_temps.into_iter().reduce(f32::max),
        avg_power_w: avg_power,
        peak_power_w: powers.into_iter().reduce(f32::max),
        power_source,
        charging_detected,
        fps_per_watt,
        avg_ram_used_mb: round1(samples.iter().map(|s| s.ram_used_mb).sum::<f32>() / samples.len() as f32),
        peak_ram_used_mb: round1(samples.iter().map(|s| s.ram_used_mb).fold(0.0f32, f32::max)),
        peak_app_ram_mb: samples.iter().filter_map(|s| s.app_ram_mb).reduce(f32::max),
    }
}

pub fn parse_battery_charging_state(batt_section: &str) -> ChargingState {
    let mut ac = false;
    let mut usb = false;
    let mut wireless = false;
    let mut status_code = "";
    for line in batt_section.lines() {
        let Some((k, v)) = line.split_once(':') else { continue };
        let val = v.trim();
        match k.trim() {
            "AC powered" => ac = val.eq_ignore_ascii_case("true"),
            "USB powered" => usb = val.eq_ignore_ascii_case("true"),
            "Wireless powered" => wireless = val.eq_ignore_ascii_case("true"),
            "status" => status_code = val,
            _ => {}
        }
    }
    match status_code {
        "5" => ChargingState::Full,
        "2" => {
            if ac {
                ChargingState::ChargingAc
            } else if usb {
                ChargingState::ChargingUsb
            } else if wireless {
                ChargingState::ChargingWireless
            } else {
                ChargingState::ChargingUsb
            }
        }
        "3" => ChargingState::Discharging,
        "4" => {
            if ac {
                ChargingState::ChargingAc
            } else if usb {
                ChargingState::ChargingUsb
            } else if wireless {
                ChargingState::ChargingWireless
            } else {
                ChargingState::NotCharging
            }
        }
        _ => {
            if ac {
                ChargingState::ChargingAc
            } else if usb {
                ChargingState::ChargingUsb
            } else if wireless {
                ChargingState::ChargingWireless
            } else {
                ChargingState::Unknown
            }
        }
    }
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

    pub fn sample(&mut self, adb: &AdbClient, override_pkg: Option<&str>) -> Option<PerfSample> {
        if self.start_mono.is_none() {
            self.start_mono = Some(Instant::now());
            self.probe_static_hw(adb);
        }
        self.tick_count += 1;

        let refresh_meta = self
            .last_meta_poll
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(1500));

        // Zero-fork fast batch: single grep for CPU freqs, thermal zones, battery sysfs, and optional GPU load (~180-230ms)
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
            let quoted = format!("'{}'", layer.replace('\'', "'\\''"));
            batch.push_str(&format!(
                "; echo '===SF==='; dumpsys SurfaceFlinger --latency {} 2>/dev/null",
                quoted
            ));
        }

        let res = adb.shell(&[&batch]);
        if !res.ok {
            return None;
        }
        if refresh_meta {
            self.last_meta_poll = Some(Instant::now());
        }

        let mut sections: HashMap<String, String> = HashMap::new();
        let mut cur_key = String::new();
        let mut buf = Vec::new();
        for line in res.stdout.lines() {
            if line.starts_with("===") && line.ends_with("===") {
                if !cur_key.is_empty() {
                    sections.insert(cur_key.clone(), buf.join("\n"));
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

        let curr_stats = parse_proc_stat_all(sections.get("STAT").map(|s| s.as_str()).unwrap_or(""));
        let delta_pct = |key: &str, prev: &HashMap<String, (u64, u64)>| -> f32 {
            let (Some(&(t2, i2)), Some(&(t1, i1))) = (curr_stats.get(key), prev.get(key)) else {
                return 0.0;
            };
            let dt = t2.saturating_sub(t1);
            let di = i2.saturating_sub(i1);
            if dt == 0 {
                return 0.0;
            }
            round1(((1.0 - (di as f64 / dt as f64)) * 100.0).clamp(0.0, 100.0) as f32)
        };
        let cpu_pct = delta_pct("cpu", &self.prev_stats);
        let mut per_core_load = [0.0f32; 8];
        for (i, slot) in per_core_load.iter_mut().enumerate() {
            *slot = delta_pct(&format!("cpu{}", i), &self.prev_stats);
        }
        self.prev_stats = curr_stats;

        let mut per_core_mhz = [0u32; 8];
        for line in sections.get("FREQ").map(|s| s.as_str()).unwrap_or("").lines() {
            if let Some((cid, khz)) = Self::parse_cpu_grep_line(line) {
                if cid < 8 {
                    per_core_mhz[cid] = khz / 1000;
                }
            }
        }
        let cpu_max_mhz = per_core_mhz.iter().copied().max().unwrap_or(0);
        let mut uniq_f: Vec<u32> = per_core_mhz.iter().copied().filter(|&f| f > 0).collect();
        uniq_f.sort_unstable();
        uniq_f.dedup();
        let cpu_cluster_mhz = if uniq_f.is_empty() {
            "-".into()
        } else {
            let tail = &uniq_f[uniq_f.len().saturating_sub(3)..];
            format!("{} MHz", tail.iter().map(|f| f.to_string()).collect::<Vec<_>>().join(" / "))
        };

        let mem = parse_meminfo_detailed(sections.get("MEM").map(|s| s.as_str()).unwrap_or(""));
        let mut mapped_tz = String::new();
        for line in sections.get("TZ").map(|s| s.as_str()).unwrap_or("").lines() {
            if let Some((dir, val)) = line.split_once("/temp:") {
                if let Some(ztype) = self.tz_type_map.get(dir.trim()) {
                    mapped_tz.push_str(ztype);
                    mapped_tz.push('=');
                    mapped_tz.push_str(val.trim());
                    mapped_tz.push('\n');
                }
            } else if line.contains('=') {
                mapped_tz.push_str(line);
                mapped_tz.push('\n');
            }
        }
        let tz = parse_thermal_zones(&mapped_tz);
        let therm = parse_thermalservice(sections.get("THERM").map(|s| s.as_str()).unwrap_or(""));
        let sysfs_pwr = parse_sysfs_power(sections.get("PWR").map(|s| s.as_str()).unwrap_or(""));
        let gpu_util_pct = parse_gpu_utilization(sections.get("GPUU").map(|s| s.as_str()).unwrap_or(""));
        let gpu_clock_mhz = parse_gpu_clock_mhz(sections.get("GPUC").map(|s| s.as_str()).unwrap_or(""));
        if let Some(gpuv_sec) = sections.get("GPUV") {
            if let Some(vram) = parse_gpu_vram_mb(gpuv_sec) {
                self.last_gpu_vram_mb = Some(vram);
            }
        }

        // Prioritize `dumpsys thermalservice` (Android 15/16 SELinux-resilient) and backfill missing zones from `/sys/class/thermal/`.
        // Track exact provenance so the UI & report never misrepresent cluster/sysfs readings as direct per-core HAL readings.
        let hal_has_cores = !therm.cpu_per_core.is_empty();
        let sysfs_has_cores = !tz.cpu_per_core.is_empty();
        let cpu_temp_c = therm.cpu_temp_c.or(tz.cpu_temp_c);
        let cpu_temp_source = if hal_has_cores {
            SensorSource::HalDirect
        } else if sysfs_has_cores {
            SensorSource::SysfsDirect
        } else if therm.cpu_temp_c.is_some() || tz.cpu_temp_c.is_some() {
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

        let mut core_temps = therm.cpu_per_core;
        for (cid, t) in tz.cpu_per_core {
            core_temps.entry(cid).or_insert(t);
        }
        let mut cpu_cluster_temps = therm.cpu_cluster_zones;
        for (k, v) in tz.cpu_cluster_zones {
            cpu_cluster_temps.entry(k).or_insert(v);
        }
        let mut gpu_temps = therm.gpu_per_zone;
        for (k, v) in tz.gpu_per_zone {
            gpu_temps.entry(k).or_insert(v);
        }
        let mut npu_temps = therm.npu_per_zone;
        for (k, v) in tz.npu_per_zone {
            npu_temps.entry(k).or_insert(v);
        }
        let mut extra_temps = therm.extra_temps;
        for (k, v) in tz.extra_temps {
            extra_temps.entry(k).or_insert(v);
        }

        let cores: Vec<CoreMetric> = (0..8)
            .map(|i| CoreMetric {
                core_id: i,
                load_pct: per_core_load[i],
                cur_mhz: per_core_mhz[i],
                max_mhz: self.core_max_mhz.get(&i).copied().unwrap_or(0),
                temp_c: core_temps.get(&i).copied(),
            })
            .collect();

        if let Some(batt_sec) = sections.get("BATT") {
            let cs = parse_battery_charging_state(batt_sec);
            if cs != ChargingState::Unknown {
                self.last_charging_state = cs;
            }
            for line in batt_sec.lines() {
                if let Some((k, v)) = line.split_once(':') {
                    match k.trim() {
                        "level" => {
                            if let Ok(lv) = v.trim().parse::<i32>() {
                                self.last_batt_level = Some(lv);
                            }
                        }
                        "temperature" => {
                            if let Ok(t) = v.trim().parse::<f32>() {
                                self.last_batt_temp = Some(round1(t / 10.0));
                            }
                        }
                        "voltage" => {
                            if let Ok(vi) = v.trim().parse::<f32>() {
                                self.last_batt_volt = Some(if vi > 100.0 { vi / 1000.0 } else { vi });
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        let batt_level = self.last_batt_level;
        let batt_temp_live = self.last_batt_temp;
        let batt_volt_live = self.last_batt_volt;
        let charging_state = self.last_charging_state;

        if let Some(fg_sec) = sections.get("FG") {
            let parsed_fg = parse_focused_package(fg_sec);
            if parsed_fg != "unknown" {
                self.last_fg_pkg = parsed_fg;
            }
        }
        let pkg = match override_pkg {
            Some(o) if !o.trim().is_empty() => o.trim().to_string(),
            _ => self.last_fg_pkg.clone(),
        };

        let mut sf_stats = FrameLatencyStats::default();
        let layer_stale = self
            .last_layer_poll
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(4));
        let mut need_layer_refresh =
            pkg != "unknown" && (pkg != self.cached_layer_pkg || self.cached_layer.is_none() || layer_stale);
        if let Some(sf_out) = sections.get("SF") {
            if pkg == self.cached_layer_pkg {
                let parsed = parse_surfaceflinger_latency(sf_out, self.last_sf_ns, &self.prev_frame_deltas);
                self.last_sf_ns = parsed.newest_present_ns;
                if !parsed.frame_deltas_ms.is_empty() {
                    let tail_start = parsed.frame_deltas_ms.len().saturating_sub(3);
                    self.prev_frame_deltas = parsed.frame_deltas_ms[tail_start..].to_vec();
                }
                sf_stats = parsed;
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
                    let quoted = format!("'{}'", layer.replace('\'', "'\\''"));
                    let sf_cmd = format!("dumpsys SurfaceFlinger --latency {}", quoted);
                    let sf_res = adb.shell(&[&sf_cmd]);
                    if sf_res.ok {
                        let parsed = parse_surfaceflinger_latency(
                            &sf_res.stdout,
                            self.last_sf_ns,
                            &self.prev_frame_deltas,
                        );
                        self.last_sf_ns = parsed.newest_present_ns;
                        if !parsed.frame_deltas_ms.is_empty() {
                            let tail_start = parsed.frame_deltas_ms.len().saturating_sub(3);
                            self.prev_frame_deltas = parsed.frame_deltas_ms[tail_start..].to_vec();
                        }
                        sf_stats = parsed;
                    }
                }
            }
        }

        // Fast targeted multi-process Game RAM (time-gated every 3s so 250ms ticks stay light & responsive)
        let pss_stale = self
            .last_pss_poll
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(3));
        if pkg != "unknown" && pss_stale {
            self.last_pss_poll = Some(Instant::now());
            let safe_pkg = pkg.replace('\'', "");
            let pcmd = format!(
                "for p in $(ps -A -o PID,NAME 2>/dev/null | grep -E '[[:space:]]{}(:|$)' | awk '{{print $1}}'); do dumpsys meminfo -s $p 2>/dev/null | grep -m1 'TOTAL PSS:'; done",
                safe_pkg
            );
            let mres = adb.shell(&[&pcmd]);
            if mres.ok && !mres.stdout.is_empty() {
                let mut sum_kb: u64 = 0;
                for line in mres.stdout.lines() {
                    if let Some((_, rest)) = line.split_once("TOTAL PSS:") {
                        if let Some(tok) = rest.split_whitespace().next() {
                            if let Ok(kb) = tok.replace(',', "").parse::<u64>() {
                                sum_kb += kb;
                            }
                        }
                    }
                }
                if sum_kb > 0 {
                    self.last_app_ram_mb = Some(round1(sum_kb as f32 / 1024.0));
                }
            }
        }

        let current_ma = therm.current_ma.or(sysfs_pwr.current_ma);
        let current_ma_raw = therm.current_ma_raw.or(sysfs_pwr.current_ma_raw);
        let voltage_v = therm.voltage_v.or(sysfs_pwr.voltage_v).or(batt_volt_live);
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
            .or_else(|| match (current_ma, voltage_v) {
                (Some(ma), Some(v)) => Some(round2((ma / 1000.0) * v)),
                _ => None,
            });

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
            battery_temp_c: therm.battery_temp_c.or(batt_temp_live).or(tz.battery_temp_c),
            skin_temp_c: therm.skin_temp_c.or(tz.skin_temp_c),
            power_w,
            current_ma,
            current_ma_raw,
            voltage_v,
            power_source,
            charging_state,
            battery_level: batt_level,
            thermal_status: therm.thermal_status,
            ram_used_mb: mem.used_mb,
            ram_total_mb: mem.total_mb,
            app_ram_mb: self.last_app_ram_mb,
            cores,
            cpu_cluster_temps,
            gpu_temps,
            npu_temps,
            extra_temps,
            memory: mem,
            active_layer: self.cached_layer.clone().unwrap_or_default(),
            gpu_model: self.gpu_model.clone(),
        })
    }
}

pub fn export_csv(samples: &[PerfSample], path: &Path) -> Result<(), String> {
    let mut out = String::from(
        "timestamp,wall_time,package,fps,frame_time_ms,refresh_period_ms,frames_in_tick,missed_frames,jank_count,big_jank_count,cpu_pct,cpu_max_mhz,cpu_temp_c,cpu_temp_source,gpu_temp_c,gpu_util_pct,gpu_clock_mhz,gpu_vram_mb,skin_temp_c,battery_temp_c,power_w,current_ma,current_ma_raw,voltage_v,charging_state,battery_level,thermal_status,ram_used_mb,ram_total_mb,app_ram_mb\n",
    );
    let opt = |v: Option<f32>| v.map(|x| x.to_string()).unwrap_or_default();
    for s in samples {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
            s.timestamp,
            s.wall_time,
            s.package,
            s.fps,
            s.frame_time_ms,
            s.refresh_period_ms,
            s.frame_deltas_ms.len(),
            s.missed_frame_count,
            s.jank_count,
            s.big_jank_count,
            s.cpu_pct,
            s.cpu_max_mhz,
            opt(s.cpu_temp_c),
            s.cpu_temp_source.tag(),
            opt(s.gpu_temp_c),
            opt(s.gpu_util_pct),
            s.gpu_clock_mhz.map(|x| x.to_string()).unwrap_or_default(),
            opt(s.gpu_vram_mb),
            opt(s.skin_temp_c),
            opt(s.battery_temp_c),
            opt(s.power_w),
            opt(s.current_ma),
            opt(s.current_ma_raw),
            opt(s.voltage_v),
            s.charging_state.label(),
            s.battery_level.map(|x| x.to_string()).unwrap_or_default(),
            s.thermal_status,
            s.ram_used_mb,
            s.ram_total_mb,
            opt(s.app_ram_mb),
        ));
    }
    std::fs::write(path, out).map_err(|e| e.to_string())
}

fn json_opt(v: Option<f32>) -> String {
    v.map(|x| format!("{:.2}", x)).unwrap_or_else(|| "null".into())
}

/// Interactive, self-contained offline HTML Benchmark Report with:
/// - True per-frame 1% Low, 0.1% Low, P95, P99 & refresh-rate-aware Missed/Jank/Big Jank
/// - Sensor Provenance table (HAL / Sysfs / Cluster / Calc / N/A) & Battery Charging state
/// - Synchronized hover crosshair & live telemetry inspector across all 3 charts
/// - Generated by Universal Android Profiler (UAP) - by Timothy Kenneth
pub fn export_html_report(
    samples: &[PerfSample],
    summary: &SessionSummary,
    device: &DeviceInfo,
    path: &Path,
) -> Result<(), String> {
    let mut rows_json = String::from("[");
    let mut core_peaks = [0.0f32; 8];
    let mut core_loads = [0.0f32; 8];
    let mut core_max_clks = [0u32; 8];
    let mut gpu_peaks: BTreeMap<String, f32> = BTreeMap::new();

    for (i, s) in samples.iter().enumerate() {
        if i > 0 {
            rows_json.push(',');
        }
        rows_json.push_str(&format!(
            "{{\"t\":{:.1},\"w\":\"{}\",\"fps\":{:.1},\"ft\":{:.2},\"jk\":{},\"bjk\":{},\"cpu\":{:.1},\"mhz\":{},\"ct\":{},\"gt\":{},\"sk\":{},\"bt\":{},\"pw\":{},\"ma\":{},\"ram\":{:.2},\"pss\":{}}}",
            s.timestamp,
            s.wall_time,
            s.fps,
            s.frame_time_ms,
            s.jank_count,
            s.big_jank_count,
            s.cpu_pct,
            s.cpu_max_mhz,
            json_opt(s.cpu_temp_c),
            json_opt(s.gpu_temp_c),
            json_opt(s.skin_temp_c),
            json_opt(s.battery_temp_c),
            json_opt(s.power_w),
            json_opt(s.current_ma),
            s.ram_used_mb / 1024.0,
            json_opt(s.app_ram_mb),
        ));
        for c in &s.cores {
            if c.core_id < 8 {
                if let Some(t) = c.temp_c {
                    core_peaks[c.core_id] = core_peaks[c.core_id].max(t);
                }
                core_loads[c.core_id] += c.load_pct;
                core_max_clks[c.core_id] = core_max_clks[c.core_id].max(c.max_mhz.max(c.cur_mhz));
            }
        }
        for (k, &v) in &s.gpu_temps {
            let e = gpu_peaks.entry(k.clone()).or_insert(0.0);
            if v > *e {
                *e = v;
            }
        }
    }
    rows_json.push(']');

    let n_f = samples.len().max(1) as f32;
    let mut core_rows_html = String::new();
    for i in 0..8 {
        let avg_l = round1(core_loads[i] / n_f);
        let pk_t = if core_peaks[i] > 0.0 {
            format!("{:.1}°C", core_peaks[i])
        } else {
            "--".into()
        };
        let clk = if core_max_clks[i] > 0 {
            format!("{} MHz", core_max_clks[i])
        } else {
            "--".into()
        };
        core_rows_html.push_str(&format!(
            "<tr><td><b>CPU{i}</b></td><td>{avg_l}%</td><td>{clk}</td><td class='c-purple'>{pk_t}</td></tr>"
        ));
    }

    let mut gpu_rows_html = String::new();
    if let (Some(avg_u), Some(pk_u)) = (summary.avg_gpu_util_pct, summary.peak_gpu_util_pct) {
        gpu_rows_html.push_str(&format!(
            "<tr><td><b>GPU Utilization</b></td><td class='c-cyan'>Avg {avg_u:.1}% / Peak {pk_u:.1}%</td></tr>"
        ));
    }
    if let Some(pk_clk) = summary.peak_gpu_clock_mhz {
        gpu_rows_html.push_str(&format!(
            "<tr><td><b>Peak GPU Clock</b></td><td class='c-cyan'>{pk_clk} MHz</td></tr>"
        ));
    }
    if let Some(pk_vram) = summary.peak_gpu_vram_mb {
        gpu_rows_html.push_str(&format!(
            "<tr><td><b>Peak GPU VRAM</b></td><td class='c-cyan'>{pk_vram:.1} MB</td></tr>"
        ));
    }
    if gpu_peaks.is_empty() && gpu_rows_html.is_empty() {
        gpu_rows_html.push_str("<tr><td colspan='2' class='muted'>No per-zone GPU sensors reported (restricted on device)</td></tr>");
    } else {
        for (k, v) in &gpu_peaks {
            gpu_rows_html.push_str(&format!(
                "<tr><td><b>{k}</b></td><td class='c-pink'>{v:.1}°C</td></tr>"
            ));
        }
    }

    let fmt1 = |v: Option<f32>, u: &str| v.map(|x| format!("{x:.1}{u}")).unwrap_or_else(|| "--".into());
    let fmt2 = |v: Option<f32>, u: &str| v.map(|x| format!("{x:.2}{u}")).unwrap_or_else(|| "--".into());
    let gpu_name = samples
        .last()
        .map(|s| s.gpu_model.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Detected via SurfaceFlinger");
    let frame_stat_mode = if summary.per_frame_stats {
        format!("True per-frame ({} frames)", summary.total_frames)
    } else {
        "Per-sample fallback".into()
    };
    let hz_label = if summary.display_refresh_hz > 0.0 {
        format!("{:.0}Hz", summary.display_refresh_hz)
    } else {
        format!("{}Hz", device.max_refresh_hz)
    };
    let pwr_note = if summary.charging_detected {
        "External power active (net battery current)".to_string()
    } else {
        format!("Battery drain · {}", summary.power_source.tag())
    };
    let gpu_util_src = if summary.peak_gpu_util_pct.is_some() {
        "Sysfs (kgsl/ged/mali)"
    } else {
        "N/A (SELinux restricted)"
    };
    let gpu_vram_src = if summary.peak_gpu_vram_mb.is_some() {
        "dumpsys gpu (Global total)"
    } else {
        "N/A"
    };

    let doc = format!(
        r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8"/>
<meta name="viewport" content="width=device-width,initial-scale=1"/>
<title>UAP Report - {pkg} ({model})</title>
<style>
:root{{--bg:#0D0F13;--surf:#141821;--surf2:#1A1F2B;--line:#252B3B;--txt:#F1F4F9;--sub:#9AA3B5;--muted:#6B7487;--gold:#FACC15;--green:#22C55E;--cyan:#0EA5E9;--purple:#A855F7;--pink:#EC4899;--orange:#F97316;--amber:#F59E0B;--red:#EF4444;}}
*{{box-sizing:border-box}}
body{{margin:0;padding:28px 20px 48px;background:var(--bg);color:var(--txt);font-family:'Segoe UI',system-ui,-apple-system,sans-serif;line-height:1.45}}
.wrap{{max-width:1120px;margin:0 auto}}
.mono{{font-family:Consolas,'JetBrains Mono',monospace;font-variant-numeric:tabular-nums}}
.top{{display:flex;justify-content:space-between;align-items:flex-end;flex-wrap:wrap;gap:12px;padding-bottom:16px;border-bottom:1px solid var(--line)}}
.brand{{display:flex;align-items:center;gap:10px}}
.brand h1{{margin:0;font-size:24px;letter-spacing:-0.02em}}
.pill{{font-size:11px;font-weight:700;padding:3px 8px;border-radius:4px;background:rgba(250,204,21,.14);color:var(--gold);text-transform:uppercase}}
.src-tag{{font-size:10px;font-weight:700;padding:2px 6px;border-radius:3px;background:var(--surf2);border:1px solid var(--line);color:var(--sub);text-transform:uppercase}}
.meta{{color:var(--sub);font-size:12.5px;margin-top:6px}}
.meta b{{color:var(--txt)}}
.author{{font-size:12px;color:var(--muted);text-align:right}}
.author b{{color:var(--sub)}}
.kpi-strip{{display:grid;grid-template-columns:repeat(auto-fit,minmax(195px,1fr));gap:0;border-bottom:1px solid var(--line);margin:18px 0 22px}}
.kpi{{padding:14px 16px 18px;border-right:1px solid var(--line)}}
.kpi:last-child{{border-right:none}}
.kpi .lbl{{font-size:10.5px;font-weight:700;letter-spacing:.06em;text-transform:uppercase;color:var(--muted)}}
.kpi .val{{font-size:28px;font-weight:700;margin:4px 0 6px;letter-spacing:-0.02em}}
.kpi .sub{{font-size:12px;color:var(--sub)}}
.sec-title{{font-size:11px;font-weight:700;letter-spacing:.08em;text-transform:uppercase;color:var(--muted);margin:24px 0 10px}}
.dist-bar{{display:flex;height:14px;border-radius:4px;overflow:hidden;background:var(--surf2);margin:8px 0 10px}}
.dist-legend{{display:flex;flex-wrap:wrap;gap:16px;font-size:12px;color:var(--sub)}}
.dot{{display:inline-block;width:8px;height:8px;border-radius:50%;margin-right:6px}}
.inspector{{position:sticky;top:8px;z-index:10;background:rgba(20,24,33,.94);backdrop-filter:blur(8px);border:1px solid var(--line);border-radius:6px;padding:10px 14px;margin:16px 0;display:flex;flex-wrap:wrap;gap:14px;align-items:center;font-size:12px}}
.inspector .tag{{color:var(--muted);font-weight:700;text-transform:uppercase;font-size:10.5px}}
.chart-block{{margin-bottom:22px}}
.chart-head{{display:flex;justify-content:space-between;align-items:center;flex-wrap:wrap;gap:8px;margin-bottom:6px}}
.chart-head h3{{margin:0;font-size:14px;font-weight:600}}
.badges{{display:flex;flex-wrap:wrap;gap:8px;font-size:11.5px}}
.badge{{padding:2px 8px;border-radius:4px;background:var(--surf2);border:1px solid var(--line)}}
canvas.chart{{width:100%;height:220px;display:block;background:var(--surf);border-radius:6px;cursor:crosshair}}
.tables{{display:grid;grid-template-columns:1.25fr 1fr;gap:24px;margin-top:24px;padding-top:18px;border-top:1px solid var(--line)}}
@media(max-width:820px){{.tables{{grid-template-columns:1fr}}.kpi{{border-right:none;border-bottom:1px solid var(--line)}}}}
table{{width:100%;border-collapse:collapse;font-size:12.5px}}
th{{text-align:left;font-size:10.5px;text-transform:uppercase;letter-spacing:.05em;color:var(--muted);padding:7px 8px;border-bottom:1px solid var(--line)}}
td{{padding:7px 8px;border-bottom:1px solid rgba(37,43,59,.6)}}
.c-gold{{color:var(--gold)}}.c-green{{color:var(--green)}}.c-cyan{{color:var(--cyan)}}.c-purple{{color:var(--purple)}}.c-pink{{color:var(--pink)}}.c-orange{{color:var(--orange)}}.c-amber{{color:var(--amber)}}.c-red{{color:var(--red)}}.muted{{color:var(--muted)}}
footer{{margin-top:34px;padding-top:16px;border-top:1px solid var(--line);display:flex;justify-content:space-between;flex-wrap:wrap;gap:8px;font-size:12px;color:var(--muted)}}
</style>
</head>
<body>
<div class="wrap">
  <div class="top">
    <div>
      <div class="brand">
        <h1>Universal Android Profiler Report</h1>
        <span class="pill">UAP Telemetry</span>
      </div>
      <div class="meta">
        Target: <b class="mono">{pkg}</b> &nbsp;·&nbsp;
        Device: <b>{model}</b> ({brand} / {codename}) &nbsp;·&nbsp;
        SoC: <b class="mono">{soc}</b> &nbsp;·&nbsp;
        OS: <b>{hos}</b> (Android {andr})
      </div>
      <div class="meta">
        Duration: <b class="mono">{dur}s</b> ({cnt} ticks · {frame_stat_mode} · Panel {hz_label}) &nbsp;·&nbsp;
        GPU: <span class="mono">{gpu_name}</span> &nbsp;·&nbsp;
        Captured: <span class="mono">{now}</span>
      </div>
    </div>
    <div class="author">
      Generated by <b>Universal Android Profiler (UAP) v{ver}</b><br/>
      Created by <b>Timothy Kenneth</b>
    </div>
  </div>

  <div class="kpi-strip">
    <div class="kpi">
      <div class="lbl">Average FPS</div>
      <div class="val c-gold mono">{afps}</div>
      <div class="sub mono">Peak {maxfps} · Min {minfps} · σ {sd}<br/>1% Low {low1} · 0.1% Low {low01}</div>
    </div>
    <div class="kpi">
      <div class="lbl">Frame Pacing (Per-Frame)</div>
      <div class="val mono">{aft} ms</div>
      <div class="sub mono">P95 {p95}ms · P99 {p99}ms<br/>Missed {missed} · Janks {j} · Big {bj}</div>
    </div>
    <div class="kpi">
      <div class="lbl">Battery Power</div>
      <div class="val c-green mono">{apwr}</div>
      <div class="sub mono">Peak {ppwr} · Eff {fpw}<br/>{pwr_note}</div>
    </div>
    <div class="kpi">
      <div class="lbl">SoC &amp; Chassis Thermals</div>
      <div class="val c-purple mono">{pcpu}</div>
      <div class="sub mono">CPU Avg {acpu_t} ({cpu_src}) · GPU {pgpu}<br/>Skin {pskin} · Batt {pbatt}</div>
    </div>
    <div class="kpi">
      <div class="lbl">Memory &amp; Game PSS</div>
      <div class="val c-cyan mono">{aram:.2} GB</div>
      <div class="sub mono">Peak RAM {pram_sys:.2} GB<br/>Peak Game PSS: {pgame_ram}</div>
    </div>
  </div>

  <div class="sec-title">FPS Stability Distribution</div>
  <div class="dist-bar">
    <div style="width:{p120}%;background:var(--green)" title="110+ FPS: {p120}%"></div>
    <div style="width:{p90}%;background:var(--gold)" title="80-109 FPS: {p90}%"></div>
    <div style="width:{p60}%;background:var(--amber)" title="55-79 FPS: {p60}%"></div>
    <div style="width:{plow}%;background:var(--red)" title="<55 FPS: {plow}%"></div>
  </div>
  <div class="dist-legend mono">
    <span><i class="dot" style="background:var(--green)"></i>110-120+ FPS: <b>{p120}%</b></span>
    <span><i class="dot" style="background:var(--gold)"></i>80-109 FPS: <b>{p90}%</b></span>
    <span><i class="dot" style="background:var(--amber)"></i>55-79 FPS: <b>{p60}%</b></span>
    <span><i class="dot" style="background:var(--red)"></i>&lt;55 FPS: <b>{plow}%</b></span>
  </div>

  <div class="inspector mono" id="insp">
    <span class="tag">Hover any chart to inspect</span>
    <span id="insp-val" class="muted">Synchronized crosshair across FPS, SoC Thermals &amp; Battery Power</span>
  </div>

  <div class="chart-block">
    <div class="chart-head">
      <h3>Frame Rate Timeline (FPS)</h3>
      <div class="badges mono">
        <span class="badge c-gold">Peak {maxfps}</span>
        <span class="badge c-green">Avg {afps}</span>
        <span class="badge c-amber">1% Low {low1}</span>
        <span class="badge c-red">0.1% Low {low01}</span>
      </div>
    </div>
    <canvas class="chart" id="c-fps"></canvas>
  </div>

  <div class="chart-block">
    <div class="chart-head">
      <h3>CPU Utilization (%) &amp; Live SoC Thermals (°C)</h3>
      <div class="badges mono">
        <span class="badge c-cyan">CPU Avg {acpu}% · Peak {pkcpu}%</span>
        <span class="badge c-purple">CPU °C Avg {acpu_t} · Peak {pcpu}</span>
        <span class="badge c-pink">GPU °C Avg {agpu_t} · Peak {pgpu}</span>
      </div>
    </div>
    <canvas class="chart" id="c-cpu"></canvas>
  </div>

  <div class="chart-block">
    <div class="chart-head">
      <h3>Battery Power (W) &amp; Skin / Battery Thermals (°C)</h3>
      <div class="badges mono">
        <span class="badge c-green">Power Avg {apwr} · Peak {ppwr}</span>
        <span class="badge c-orange">Skin Avg {askin_t} · Peak {pskin}</span>
        <span class="badge c-amber">Batt Avg {abatt_t} · Peak {pbatt}</span>
      </div>
    </div>
    <canvas class="chart" id="c-pwr"></canvas>
  </div>

  <div class="tables">
    <div>
      <div class="sec-title" style="margin-top:0">CPU Per-Core Summary (CPU0 - CPU7) <span class="src-tag">{cpu_src}</span></div>
      <table class="mono">
        <thead><tr><th>Core</th><th>Avg Load</th><th>Max Clock</th><th>Peak Temp</th></tr></thead>
        <tbody>{core_rows_html}</tbody>
      </table>
      <div class="sec-title">Sensor Provenance &amp; Confidence</div>
      <table class="mono">
        <thead><tr><th>Domain</th><th>Source</th><th>Detail</th></tr></thead>
        <tbody>
          <tr><td>Frame Pacing</td><td><span class="src-tag">SurfaceFlinger</span></td><td>{frame_stat_mode}</td></tr>
          <tr><td>CPU Thermals</td><td><span class="src-tag">{cpu_src}</span></td><td>{cpu_src_desc}</td></tr>
          <tr><td>GPU Thermals</td><td><span class="src-tag">{gpu_src}</span></td><td>{gpu_src_desc}</td></tr>
          <tr><td>GPU Utilization</td><td><span class="src-tag">{gpu_util_src}</span></td><td>SELinux-safe optional probe</td></tr>
          <tr><td>GPU VRAM</td><td><span class="src-tag">{gpu_vram_src}</span></td><td>Global renderer allocation</td></tr>
          <tr><td>Battery Power</td><td><span class="src-tag">{pwr_src}</span></td><td>{pwr_note}</td></tr>
        </tbody>
      </table>
    </div>
    <div>
      <div class="sec-title" style="margin-top:0">GPU Thermal Zones (Peak) <span class="src-tag">{gpu_src}</span></div>
      <table class="mono">
        <thead><tr><th>Zone</th><th>Peak Temp</th></tr></thead>
        <tbody>{gpu_rows_html}</tbody>
      </table>
      <div class="sec-title">Session Metric Breakdown</div>
      <table class="mono">
        <thead><tr><th>Metric</th><th>Average</th><th>Peak</th></tr></thead>
        <tbody>
          <tr><td>Frame Rate</td><td class="c-gold">{afps} FPS</td><td class="c-gold">{maxfps} FPS</td></tr>
          <tr><td>CPU Load</td><td class="c-cyan">{acpu}%</td><td class="c-cyan">{pkcpu}%</td></tr>
          <tr><td>CPU Temp</td><td class="c-purple">{acpu_t}</td><td class="c-purple">{pcpu}</td></tr>
          <tr><td>GPU Temp</td><td class="c-pink">{agpu_t}</td><td class="c-pink">{pgpu}</td></tr>
          <tr><td>Skin Temp</td><td class="c-orange">{askin_t}</td><td class="c-orange">{pskin}</td></tr>
          <tr><td>Battery Temp</td><td class="c-amber">{abatt_t}</td><td class="c-amber">{pbatt}</td></tr>
          <tr><td>Battery Power</td><td class="c-green">{apwr}</td><td class="c-green">{ppwr}</td></tr>
        </tbody>
      </table>
    </div>
  </div>

  <footer>
    <span><b>Universal Android Profiler (UAP) v{ver}</b> - Zero-Root Android Telemetry &amp; Optimizer</span>
    <span>Created by <b>Timothy Kenneth</b> · Offline Interactive Report</span>
  </footer>
</div>

<script>
const DATA = {rows_json};
const META = {{
  avgFps: {afps}, peakFps: {maxfps}, low1: {low1},
  avgCpu: {acpu}, peakCpu: {pkcpu},
  peakCt: {peak_ct_js}, avgCt: {avg_ct_js},
  peakPw: {peak_pw_js}, avgPw: {avg_pw_js}
}};
let hoverIdx = -1;

function drawChart(canvasId, cfg) {{
  const c = document.getElementById(canvasId);
  if (!c || DATA.length === 0) return;
  const dpr = window.devicePixelRatio || 1;
  const W = c.clientWidth || 960;
  const H = 220;
  c.width = W * dpr;
  c.height = H * dpr;
  const ctx = c.getContext('2d');
  ctx.scale(dpr, dpr);

  const pl = 44, pr = 16, pt = 18, pb = 26;
  const pw = W - pl - pr, ph = H - pt - pb;
  const n = DATA.length;
  const xAt = i => pl + (n <= 1 ? 0 : (i / (n - 1)) * pw);
  const yAt = v => pt + ph * (1 - Math.max(0, Math.min(cfg.yMax, v)) / cfg.yMax);

  // Clean subtle Y-axis ticks (no heavy grid box)
  ctx.font = '10.5px Consolas, monospace';
  ctx.fillStyle = '#6B7487';
  ctx.textAlign = 'right';
  for (const tv of cfg.yTicks) {{
    const y = yAt(tv);
    ctx.strokeStyle = 'rgba(255,255,255,0.04)';
    ctx.lineWidth = 1;
    ctx.beginPath(); ctx.moveTo(pl, y); ctx.lineTo(W - pr, y); ctx.stroke();
    ctx.fillText(tv, pl - 8, y + 3.5);
  }}
  // X-axis time labels
  ctx.textAlign = 'center';
  const step = Math.max(1, Math.floor(n / 7));
  for (let i = 0; i < n; i += step) {{
    ctx.fillText(DATA[i].t.toFixed(0) + 's', xAt(i), H - 8);
  }}

  // Series lines + optional gradient area fill
  for (const s of cfg.series) {{
    const pts = [];
    for (let i = 0; i < n; i++) {{
      const v = DATA[i][s.key];
      if (v !== null && v !== undefined) pts.push([xAt(i), yAt(v), i, v]);
    }}
    if (pts.length === 0) continue;
    if (s.fill) {{
      const g = ctx.createLinearGradient(0, pt, 0, pt + ph);
      g.addColorStop(0, s.fill);
      g.addColorStop(1, 'rgba(0,0,0,0)');
      ctx.fillStyle = g;
      ctx.beginPath();
      ctx.moveTo(pts[0][0], pt + ph);
      for (const p of pts) ctx.lineTo(p[0], p[1]);
      ctx.lineTo(pts[pts.length - 1][0], pt + ph);
      ctx.closePath();
      ctx.fill();
    }}
    ctx.strokeStyle = s.color;
    ctx.lineWidth = 2;
    ctx.beginPath();
    pts.forEach((p, idx) => idx === 0 ? ctx.moveTo(p[0], p[1]) : ctx.lineTo(p[0], p[1]));
    ctx.stroke();
  }}

  // Jank dots on FPS chart
  if (cfg.janks) {{
    ctx.fillStyle = '#EF4444';
    for (let i = 0; i < n; i++) {{
      if (DATA[i].jk > 0 || DATA[i].bjk > 0) {{
        ctx.beginPath();
        ctx.arc(xAt(i), yAt(DATA[i].fps), 3.6, 0, Math.PI * 2);
        ctx.fill();
      }}
    }}
  }}

  // Annotated reference lines (Peak / Avg / 1% Low)
  for (const ref of cfg.refs) {{
    if (ref.val === null || ref.val === undefined || ref.val <= 0) continue;
    const y = yAt(ref.val);
    ctx.save();
    ctx.setLineDash([4, 4]);
    ctx.strokeStyle = ref.color;
    ctx.lineWidth = 1.1;
    ctx.beginPath(); ctx.moveTo(pl, y); ctx.lineTo(W - pr, y); ctx.stroke();
    ctx.restore();
    const lbl = ref.label;
    ctx.font = 'bold 10px Consolas, monospace';
    const tw = ctx.measureText(lbl).width + 10;
    const bx = ref.align === 'left' ? pl + 6 : W - pr - tw - 4;
    const by = Math.max(pt + 2, Math.min(pt + ph - 16, y - 8));
    ctx.fillStyle = 'rgba(13,15,19,0.88)';
    ctx.fillRect(bx, by, tw, 15);
    ctx.strokeStyle = ref.color;
    ctx.lineWidth = 1;
    ctx.strokeRect(bx, by, tw, 15);
    ctx.fillStyle = ref.color;
    ctx.textAlign = 'left';
    ctx.fillText(lbl, bx + 5, by + 11);
  }}

  // Synchronized hover crosshair
  if (hoverIdx >= 0 && hoverIdx < n) {{
    const hx = xAt(hoverIdx);
    ctx.save();
    ctx.strokeStyle = 'rgba(241,244,249,0.45)';
    ctx.lineWidth = 1;
    ctx.beginPath(); ctx.moveTo(hx, pt); ctx.lineTo(hx, pt + ph); ctx.stroke();
    for (const s of cfg.series) {{
      const v = DATA[hoverIdx][s.key];
      if (v !== null && v !== undefined) {{
        ctx.fillStyle = s.color;
        ctx.beginPath(); ctx.arc(hx, yAt(v), 4, 0, Math.PI * 2); ctx.fill();
      }}
    }}
    ctx.restore();
  }}
}}

const CHARTS = [
  ['c-fps', {{
    yMax: 130, yTicks: [0, 30, 60, 90, 120], janks: true,
    series: [{{ key: 'fps', color: '#FFD400', fill: 'rgba(255,212,0,0.16)' }}],
    refs: [
      {{ val: META.peakFps, color: '#22C55E', label: 'PEAK ' + META.peakFps, align: 'left' }},
      {{ val: META.avgFps, color: '#FFD400', label: 'AVG ' + META.avgFps, align: 'right' }},
      {{ val: META.low1, color: '#F59E0B', label: '1% LOW ' + META.low1, align: 'left' }}
    ]
  }}],
  ['c-cpu', {{
    yMax: 105, yTicks: [0, 25, 50, 75, 100],
    series: [
      {{ key: 'cpu', color: '#0EA5E9', fill: 'rgba(14,165,233,0.14)' }},
      {{ key: 'ct', color: '#A855F7' }},
      {{ key: 'gt', color: '#EC4899' }}
    ],
    refs: [
      {{ val: META.peakCt, color: '#A855F7', label: 'PEAK CPU ' + META.peakCt + '°C', align: 'right' }},
      {{ val: META.avgCpu, color: '#0EA5E9', label: 'AVG LOAD ' + META.avgCpu + '%', align: 'left' }}
    ]
  }}],
  ['c-pwr', {{
    yMax: 60, yTicks: [0, 15, 30, 45, 60],
    series: [
      {{ key: 'pw', color: '#22C55E', fill: 'rgba(34,197,94,0.14)' }},
      {{ key: 'sk', color: '#F97316' }},
      {{ key: 'bt', color: '#F59E0B' }}
    ],
    refs: [
      {{ val: META.peakPw, color: '#22C55E', label: 'PEAK ' + META.peakPw + 'W', align: 'left' }},
      {{ val: META.avgPw, color: '#4ADE80', label: 'AVG ' + META.avgPw + 'W', align: 'right' }}
    ]
  }}]
];

function renderAll() {{ CHARTS.forEach(([id, cfg]) => drawChart(id, cfg)); }}

function updateInspector(idx) {{
  const el = document.getElementById('insp-val');
  if (idx < 0 || idx >= DATA.length) {{
    el.innerHTML = 'Synchronized crosshair across FPS, SoC Thermals &amp; Power';
    el.className = 'muted';
    return;
  }}
  const d = DATA[idx];
  el.className = '';
  el.innerHTML =
    `<b>${{d.t.toFixed(1)}}s</b> (${{d.w}}) &nbsp;·&nbsp; ` +
    `<span class="c-gold">FPS <b>${{d.fps}}</b></span> (${{d.ft}}ms) &nbsp;·&nbsp; ` +
    `<span class="c-cyan">CPU <b>${{d.cpu}}%</b></span> (${{d.mhz}}MHz) &nbsp;·&nbsp; ` +
    `<span class="c-purple">CPU <b>${{d.ct ?? '--'}}°C</b></span> &nbsp;·&nbsp; ` +
    `<span class="c-pink">GPU <b>${{d.gt ?? '--'}}°C</b></span> &nbsp;·&nbsp; ` +
    `<span class="c-green"><b>${{d.pw ?? '--'}}W</b></span> &nbsp;·&nbsp; ` +
    `<span class="c-orange">Skin <b>${{d.sk ?? '--'}}°C</b></span> &nbsp;·&nbsp; ` +
    `<span class="c-amber">Batt <b>${{d.bt ?? '--'}}°C</b></span> &nbsp;·&nbsp; ` +
    `RAM <b>${{d.ram}}GB</b>` + (d.pss ? ` (PSS ${{d.pss}}MB)` : '');
}}

CHARTS.forEach(([id]) => {{
  const c = document.getElementById(id);
  c.addEventListener('mousemove', e => {{
    if (DATA.length === 0) return;
    const r = c.getBoundingClientRect();
    const pl = 44, pr = 16, pw = r.width - pl - pr;
    const ratio = Math.max(0, Math.min(1, (e.clientX - r.left - pl) / pw));
    hoverIdx = Math.round(ratio * (DATA.length - 1));
    updateInspector(hoverIdx);
    renderAll();
  }});
  c.addEventListener('mouseleave', () => {{ hoverIdx = -1; updateInspector(-1); renderAll(); }});
}});
window.addEventListener('resize', renderAll);
renderAll();
</script>
</body>
</html>"##,
        pkg = summary.package,
        model = device.model,
        brand = device.brand,
        codename = device.codename,
        soc = device.soc,
        hos = device.hyperos_version,
        andr = device.android_version,
        dur = summary.duration_sec,
        cnt = summary.samples_count,
        frame_stat_mode = frame_stat_mode,
        hz_label = hz_label,
        gpu_name = gpu_name,
        now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
        ver = crate::config::APP_VERSION,
        afps = summary.avg_fps,
        maxfps = summary.max_fps,
        minfps = summary.min_fps,
        low1 = summary.low_1pct_fps,
        low01 = summary.low_01pct_fps,
        sd = summary.fps_stddev,
        aft = summary.avg_frame_time_ms,
        p95 = summary.p95_frame_time_ms,
        p99 = summary.p99_frame_time_ms,
        missed = summary.total_missed_frames,
        j = summary.total_janks,
        bj = summary.total_big_janks,
        acpu = summary.avg_cpu_pct,
        pkcpu = summary.peak_cpu_pct,
        acpu_t = fmt1(summary.avg_cpu_temp_c, "°C"),
        pcpu = fmt1(summary.peak_cpu_temp_c, "°C"),
        cpu_src = summary.cpu_temp_source.tag(),
        cpu_src_desc = summary.cpu_temp_source.label(),
        gpu_src = summary.gpu_temp_source.tag(),
        gpu_src_desc = summary.gpu_temp_source.label(),
        gpu_util_src = gpu_util_src,
        gpu_vram_src = gpu_vram_src,
        pwr_src = summary.power_source.tag(),
        pwr_note = pwr_note,
        agpu_t = fmt1(summary.avg_gpu_temp_c, "°C"),
        pgpu = fmt1(summary.peak_gpu_temp_c, "°C"),
        askin_t = fmt1(summary.avg_skin_temp_c, "°C"),
        pskin = fmt1(summary.peak_skin_temp_c, "°C"),
        abatt_t = fmt1(summary.avg_battery_temp_c, "°C"),
        pbatt = fmt1(summary.peak_battery_temp_c, "°C"),
        apwr = fmt2(summary.avg_power_w, " W"),
        ppwr = fmt2(summary.peak_power_w, " W"),
        fpw = fmt1(summary.fps_per_watt, " FPS/W"),
        aram = summary.avg_ram_used_mb / 1024.0,
        pram_sys = summary.peak_ram_used_mb / 1024.0,
        pgame_ram = fmt1(summary.peak_app_ram_mb, " MB"),
        p120 = summary.pct_120,
        p90 = summary.pct_90,
        p60 = summary.pct_60,
        plow = summary.pct_low,
        core_rows_html = core_rows_html,
        gpu_rows_html = gpu_rows_html,
        rows_json = rows_json,
        peak_ct_js = json_opt(summary.peak_cpu_temp_c),
        avg_ct_js = json_opt(summary.avg_cpu_temp_c),
        peak_pw_js = json_opt(summary.peak_power_w),
        avg_pw_js = json_opt(summary.avg_power_w),
    );
    std::fs::write(path, doc).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_snapdragon_mediatek_exynos_tensor_thermal_zones_without_faking_cores() {
        let qcom = "cpu-0-0=54200\ncpu-1-0=58900\ngpu-0=46100\nnsphmx-0=44000\nddr-0=42000\n";
        let tz = parse_thermal_zones(qcom);
        assert_eq!(tz.cpu_temp_c, Some(58.9));
        assert_eq!(tz.gpu_temp_c, Some(46.1));
        assert_eq!(tz.cpu_per_core.get(&0), Some(&54.2));
        assert_eq!(tz.cpu_per_core.get(&1), Some(&58.9));
        // Must NOT fabricate core 2..7 when only 2 explicit zones exist
        assert_eq!(tz.cpu_per_core.get(&2), None);

        let mtk = "mtktscpu=61500\nmtktsgpu=51200\nap_ntc=40500\n";
        let tz2 = parse_thermal_zones(mtk);
        assert_eq!(tz2.cpu_temp_c, Some(61.5));
        assert_eq!(tz2.gpu_temp_c, Some(51.2));
        assert_eq!(tz2.skin_temp_c, Some(40.5));
        assert!(tz2.cpu_per_core.is_empty());
        assert_eq!(tz2.cpu_cluster_zones.get("MTKTSCPU"), Some(&61.5));

        let exynos_tensor = "BIG=66000\nG3D=53000\ntpu_therm=47500\nquiet_therm=39200\n";
        let tz3 = parse_thermal_zones(exynos_tensor);
        assert_eq!(tz3.cpu_temp_c, Some(66.0));
        assert_eq!(tz3.gpu_temp_c, Some(53.0));
        assert_eq!(tz3.npu_per_zone.get("TPU_THERM"), Some(&47.5));
        assert_eq!(tz3.skin_temp_c, Some(39.2));

        let mem = "Total PSS by process:\n  1,024,000K: com.mobile.legends:UnityKillsMe (pid 1234)\n    200,000K: com.mobile.legends (pid 1200)\n";
        let pss = parse_multiproc_meminfo(mem, "com.mobile.legends").unwrap();
        assert!((pss - 1195.3).abs() < 1.0);
    }

    #[test]
    fn parses_grep_cpufreq_paths() {
        assert_eq!(
            TelemetryMonitor::parse_cpu_grep_line("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq:2016000"),
            Some((0, 2016000))
        );
        assert_eq!(
            TelemetryMonitor::parse_cpu_grep_line("/sys/devices/system/cpu/cpu7/cpufreq/cpuinfo_max_freq:3206400"),
            Some((7, 3206400))
        );
        assert_eq!(TelemetryMonitor::parse_cpu_grep_line("3:1286400"), Some((3, 1286400)));
    }

    #[test]
    fn parses_thermalservice_snapdragon_and_mediatek() {
        let qcom = "\
Thermal Status: 1
Temperature{mValue=57.4, mType=0, mName=cpuss-0, mStatus=0}
Temperature{mValue=49.2, mType=1, mName=gpuss-0, mStatus=0}
Temperature{mValue=44.0, mType=9, mName=nsphmx-0, mStatus=0}
Temperature{mValue=41.5, mType=3, mName=skin-msm, mStatus=0}
Temperature{mValue=38.2, mType=2, mName=battery, mStatus=0}
Temperature{mValue=-0.65, mType=8, mName=ibat, mStatus=0}
Temperature{mValue=4.12, mType=8, mName=vbat, mStatus=0}
";
        let tq = parse_thermalservice(qcom);
        assert_eq!(tq.thermal_status, 1);
        assert_eq!(tq.cpu_temp_c, Some(57.4));
        assert_eq!(tq.gpu_temp_c, Some(49.2));
        assert_eq!(tq.skin_temp_c, Some(41.5));
        assert_eq!(tq.battery_temp_c, Some(38.2));
        assert_eq!(tq.current_ma, Some(650.0));
        assert_eq!(tq.voltage_v, Some(4.12));
        assert_eq!(tq.power_w, Some(2.68));

        let mtk = "\
Thermal Status: 0
Temperature{mValue=63.1, mType=0, mName=mtktscpu, mStatus=0}
Temperature{mValue=52.8, mType=1, mName=mtktsgpu, mStatus=0}
Temperature{mValue=43.0, mType=3, mName=mtktsAP, mStatus=0}
Temperature{mValue=39.4, mType=2, mName=battery, mStatus=0}
";
        let tm = parse_thermalservice(mtk);
        assert_eq!(tm.cpu_temp_c, Some(63.1));
        assert_eq!(tm.gpu_temp_c, Some(52.8));
        assert_eq!(tm.skin_temp_c, Some(43.0));
        assert_eq!(tm.battery_temp_c, Some(39.4));

        // Verify stale `Cached temperatures:` never leak into live `Current temperatures from HAL:`
        let cached_vs_live = "\
Thermal Status: 0
Cached temperatures:
\tTemperature{mValue=81.7, mType=0, mName=CPU1, mStatus=0}
\tTemperature{mValue=84.0, mType=0, mName=CPU0, mStatus=0}
Current temperatures from HAL:
\tTemperature{mValue=65.6, mType=0, mName=CPU0, mStatus=0}
\tTemperature{mValue=64.8, mType=0, mName=CPU1, mStatus=0}
Current cooling devices from HAL:
\tCoolingDevice{mValue=0, mType=2, mName=cpufreq-cpu1}
";
        let tl = parse_thermalservice(cached_vs_live);
        assert_eq!(tl.cpu_per_core.get(&0), Some(&65.6));
        assert_eq!(tl.cpu_per_core.get(&1), Some(&64.8));
    }

    #[test]
    fn normalizes_battery_current_and_preserves_signed_direction() {
        // Negative microamperes + microvolts (common Qualcomm/MediaTek sysfs)
        let np = normalize_battery_power(Some(-450_000.0), Some(4_200_000.0));
        assert_eq!(np.current_ma, Some(450.0));
        assert_eq!(np.current_ma_raw, Some(-450.0));
        assert_eq!(np.voltage_v, Some(4.2));
        assert_eq!(np.power_w, Some(1.89));

        // Positive milliamperes + millivolts
        let np2 = normalize_battery_power(Some(320.0), Some(3850.0));
        assert_eq!(np2.current_ma, Some(320.0));
        assert_eq!(np2.current_ma_raw, Some(320.0));
        assert_eq!(np2.voltage_v, Some(3.85));
        assert_eq!(np2.power_w, Some(1.23));

        // Missing or zero values yield None (never panic or divide by zero)
        let np3 = normalize_battery_power(None, Some(4.1));
        assert_eq!(np3.current_ma, None);
        assert_eq!(np3.voltage_v, Some(4.1));
        assert_eq!(np3.power_w, None);

        let usb_chg = "  AC powered: false\n  USB powered: true\n  status: 2\n  level: 85\n";
        assert_eq!(parse_battery_charging_state(usb_chg), ChargingState::ChargingUsb);
        assert!(parse_battery_charging_state(usb_chg).is_external_power());

        let dis = "  AC powered: false\n  USB powered: false\n  status: 3\n  level: 80\n";
        assert_eq!(parse_battery_charging_state(dis), ChargingState::Discharging);
        assert!(!parse_battery_charging_state(dis).is_external_power());
    }

    #[test]
    fn refresh_rate_aware_frame_pacing_and_true_per_frame_1pct_low() {
        // Scenario 1: 120Hz display (8.33ms budget) with steady 120 FPS + one 20ms stutter + one 100ms freeze
        let mut lines_120 = String::from("8333333\n");
        let mut t: u64 = 1_000_000_000_000;
        for i in 0..100 {
            let step_ns = match i {
                50 => 20_000_000,  // 20ms frame (> 2x 8.33ms -> Jank!)
                80 => 100_000_000, // 100ms frame (> 50ms -> Big Jank!)
                _ => 8_333_333,
            };
            t += step_ns;
            lines_120.push_str(&format!("{t}\t{t}\t{t}\n"));
        }
        let st = parse_surfaceflinger_latency(&lines_120, 0, &[]);
        assert!(st.frame_deltas_ms.len() >= 90);
        assert!(st.jank_count >= 2, "20ms & 100ms spikes at 120Hz must both count as janks");
        assert!(st.big_jank_count >= 1, "100ms spike must count as big jank");

        // Compute true per-frame 1% Low across the session: the 100ms spike MUST pull 1% Low down sharply!
        let sample = PerfSample {
            timestamp: 1.0,
            fps: st.fps,
            frame_time_ms: st.avg_frame_time_ms,
            refresh_period_ms: st.refresh_period_ms,
            frame_deltas_ms: st.frame_deltas_ms,
            missed_frame_count: st.missed_frame_count,
            jank_count: st.jank_count,
            big_jank_count: st.big_jank_count,
            ..Default::default()
        };
        let sum = compute_summary(&[sample]);
        assert!(sum.per_frame_stats);
        assert!(sum.low_1pct_fps < 30.0, "100ms stutter must tank true per-frame 1% Low, got {}", sum.low_1pct_fps);
        assert!(sum.p99_frame_time_ms >= 20.0, "P99 frame time should reflect stutter, got {}", sum.p99_frame_time_ms);

        // Scenario 2: Locked 60 FPS (16.67ms) game on a 120Hz display -> MUST have 0 false-positive janks!
        let mut lines_60_on_120 = String::from("8333333\n");
        let mut t2: u64 = 2_000_000_000_000;
        for _ in 0..40 {
            t2 += 16_666_667;
            lines_60_on_120.push_str(&format!("{t2}\t{t2}\t{t2}\n"));
        }
        let st60 = parse_surfaceflinger_latency(&lines_60_on_120, 0, &[]);
        assert_eq!(st60.missed_frame_count, 0);
        assert_eq!(st60.jank_count, 0);
        assert_eq!(st60.big_jank_count, 0);
    }

    #[test]
    fn parses_gpu_utilization_gracefully() {
        assert_eq!(
            parse_gpu_utilization("/sys/class/kgsl/kgsl-3d0/gpubusy: 45000 100000"),
            Some(45.0)
        );
        assert_eq!(
            parse_gpu_utilization("/sys/module/ged/parameters/gpu_loading:68"),
            Some(68.0)
        );
        assert_eq!(
            parse_gpu_utilization("/proc/mali/utilization:72%"),
            Some(72.0)
        );
        assert_eq!(parse_gpu_utilization(""), None);
        assert_eq!(parse_gpu_utilization("Permission denied"), None);

        assert_eq!(parse_gpu_clock_mhz("/sys/class/kgsl/kgsl-3d0/gpuclk: 850000000"), Some(850));
        assert_eq!(parse_gpu_clock_mhz("/sys/class/kgsl/kgsl-3d0/clock_mhz: 950"), Some(950));
        assert_eq!(parse_gpu_clock_mhz("/sys/class/devfreq/gpu/cur_freq: 680000"), Some(680));
        assert_eq!(parse_gpu_clock_mhz("Permission denied"), None);

        assert_eq!(parse_gpu_vram_mb("Global total: 988000256"), Some(942.2));
        assert_eq!(parse_gpu_vram_mb(""), None);
    }

    #[test]
    fn filters_hyperos_overlays_from_focus_and_surfaceflinger_layers() {
        let fg_with_gameturbo = "\
  mCurrentFocus=Window{1a2b u0 com.miui.securitycenter/com.miui.gamebooster.ui.GameTurboOverlay}
  mFocusedApp=ActivityRecord{9f8e u0 com.mobile.legends/com.moba.unityplugin.MobaGameUnityActivity t42}
";
        assert_eq!(parse_focused_package(fg_with_gameturbo), "com.mobile.legends");

        let sf_list = "\
RequestedLayerState{StatusBar#0 parentId=1}
RequestedLayerState{NotificationShade#0 parentId=1}
RequestedLayerState{com.miui.securitycenter/GameBooster#0 parentId=1}
RequestedLayerState{Background for SurfaceView[com.mobile.legends/com.moba.unityplugin.MobaGameUnityActivity]#0 parentId=2}
RequestedLayerState{SurfaceView[com.mobile.legends/com.moba.unityplugin.MobaGameUnityActivity](BLAST)#0 parentId=2}
";
        assert_eq!(
            TelemetryMonitor::select_best_layer(sf_list, "com.mobile.legends").as_deref(),
            Some("SurfaceView[com.mobile.legends/com.moba.unityplugin.MobaGameUnityActivity](BLAST)#0")
        );
    }
}
