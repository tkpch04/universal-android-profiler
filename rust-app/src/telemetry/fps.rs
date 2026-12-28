use super::{
    avg_opt, percentile_sorted, round1, round2, PerfSample, SensorSource, SessionSummary,
    NS_PER_MS, NS_PER_SEC, PENDING_FENCE_THRESHOLD,
};
use std::collections::HashMap;

const IGNORED_OVERLAY_PACKAGES: &[&str] = &[
    "com.miui.securitycenter",
    "com.android.systemui",
    "com.xiaomi.joyose",
    "com.miui.freeform",
];

pub(super) const IGNORED_LAYER_MARKERS: &[&str] = &[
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

