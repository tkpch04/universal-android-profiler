use super::{normalize_battery_power, round1};
use std::collections::{BTreeMap, HashMap};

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

