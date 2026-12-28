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
