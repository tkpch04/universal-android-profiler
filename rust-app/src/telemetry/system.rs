use super::{round1, round2, ChargingState, MemoryBreakdown};
use std::collections::{HashMap, HashSet};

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

