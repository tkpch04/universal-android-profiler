use crate::app::{MetricAgg, SensorMetricMode, SensorViewMode, UapApp};
use crate::telemetry::{ChargingState, PerfSample, SensorSource};
use crate::theme::{semantic_load_bar, semantic_temp_bar, semantic_temp_text, Palette, DANGER, SUCCESS, WARNING};
use eframe::egui::{self, Color32, RichText, Vec2};
use egui_plot::{Line, PlotPoints};
use std::collections::BTreeMap;

fn dynamic_y_bounds(vals: impl Iterator<Item = f32>) -> (f64, f64) {
    let (lo, hi) = vals.fold((f64::INFINITY, f64::NEG_INFINITY), |(mn, mx), v| {
        (mn.min(v as f64), mx.max(v as f64))
    });
    if lo.is_finite() && hi.is_finite() {
        let min_y = (lo - 2.0).floor().max(15.0);
        (min_y, (hi + 2.0).ceil().max(min_y + 8.0))
    } else {
        (30.0, 55.0)
    }
}

fn active_zones(map: &BTreeMap<String, MetricAgg>) -> Vec<(String, MetricAgg)> {
    map.iter().filter(|(_, a)| a.count > 0).map(|(k, a)| (k.clone(), *a)).collect()
}

fn fmt_sensor_val(v: f32, unit: &str) -> String {
    match unit {
        "V" => format!("{:>5.3} V", v),
        "W" => format!("{:>5.2} W", v),
        "mA" => format!("{:>4.0} mA", v),
        _ => format!("{:>5.1} C", v),
    }
}

impl UapApp {
    pub(crate) fn ui_sensors(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        self.ui_telemetry_toolbar(ui, "Hardware Sensors");
        let latest = self.perf_samples.last().cloned();
        let wide = ui.available_width() >= 860.0;
        let mmode = self.sensor_metric;

        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("View:").color(p.text_muted).size(11.5).strong());
            for (mode, lbl) in [
                (SensorViewMode::Grid, "Telemetry Grid"),
                (SensorViewMode::Graphs, "Per-Core & SoC Graphs"),
                (SensorViewMode::ThermalMap, "Thermal Map"),
            ] {
                if ui.add(self.segmented_btn(p, lbl, self.sensor_view == mode)).clicked() {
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
                if ui.add(self.segmented_btn(p, lbl, self.sensor_metric == m)).clicked() {
                    self.sensor_metric = m;
                }
            }
        });
        ui.add_space(8.0);
        Self::hairline(p, ui);
        ui.add_space(10.0);

        self.ui_sensors_health_strip(ui, p, latest.as_ref(), wide, mmode);
        ui.add_space(10.0);
        Self::hairline(p, ui);
        ui.add_space(10.0);

        match self.sensor_view {
            SensorViewMode::Graphs => self.ui_sensors_graphs(ui, p, wide, mmode),
            SensorViewMode::ThermalMap => self.ui_sensors_thermal_map(ui, p, latest.as_ref(), mmode),
            SensorViewMode::Grid => self.ui_sensors_grid(ui, p, latest.as_ref(), wide, mmode),
        }
    }

    fn agg_pick(&self, key: &str, mmode: SensorMetricMode) -> Option<f32> {
        self.sensor_agg.get(key).filter(|a| a.count > 0).map(|a| a.pick(mmode))
    }

    fn ui_sensors_health_strip(&self, ui: &mut egui::Ui, p: Palette, latest: Option<&PerfSample>, wide: bool, mmode: SensorMetricMode) {
        let cpu_t = self.agg_pick("cpu_peak", mmode);
        let gpu_t = self.agg_pick("gpu_peak", mmode);
        let pwr_v = self.agg_pick("power_w", mmode);
        let ma_v = self.agg_pick("current_ma", mmode);
        let chg_st = latest.map(|s| s.charging_state).unwrap_or(ChargingState::Unknown);

        let gpu_primary = match (gpu_t, latest.and_then(|s| s.gpu_util_pct), latest.and_then(|s| s.gpu_clock_mhz)) {
            (Some(t), Some(u), _) => format!("{:>4.1} C  {:>3.0}%", t, u),
            (Some(t), None, Some(c)) => format!("{:>4.1} C  {:>4} MHz", t, c),
            (Some(t), None, None) => format!("{:>4.1} C", t),
            (None, Some(u), _) => format!("{:>3.0}%", u),
            (None, None, Some(c)) => format!("{:>4} MHz", c),
            (None, None, None) => "--.- C".into(),
        };
        let gpu_sub = latest.map(|s| {
            let short = s.gpu_model.split(',').next().unwrap_or("GPU").trim();
            let base = if short.is_empty() { format!("{}z", self.gpu_agg.len()) } else { format!("{} ({}z)", short, self.gpu_agg.len()) };
            match (s.gpu_clock_mhz, s.gpu_vram_mb) {
                (Some(c), Some(v)) => format!("{}  |  {} MHz  |  VRAM {:>4.0} MB", base, c, v),
                (Some(c), None) => format!("{}  |  {} MHz", base, c),
                (None, Some(v)) => format!("{}  |  VRAM {:>4.0} MB", base, v),
                (None, None) => base,
            }
        }).unwrap_or_else(|| "Detecting GPU...".into());

        let pwr_sub = ma_v.map(|ma| {
            let raw_s = latest.and_then(|s| s.current_ma_raw).map(|r| format!("{:>+5.0} mA", r)).unwrap_or_else(|| format!("{:>4.0} mA", ma));
            if chg_st.is_external_power() {
                format!("{}  |  {} (unplug for SoC draw)", raw_s, chg_st.short_tag())
            } else {
                format!("{}  |  ~{:>2.0}%/hr est", raw_s, (ma / 6000.0) * 100.0)
            }
        }).unwrap_or_else(|| "---- mA  |  ~--%/hr est".into());

        let strip: [(&str, String, Color32, String); 4] = [
            (
                "CPU PACKAGE",
                latest.map(|s| format!("{:>3.0}%  {:.2} GHz", s.cpu_pct, s.cpu_max_mhz as f32 / 1000.0)).unwrap_or_else(|| " --%  -.-- GHz".into()),
                p.text_primary,
                cpu_t.map(|t| format!("Hot {:>4.1}C  |  Headroom {:>2.0}C", t, (85.0 - t).max(0.0))).unwrap_or_else(|| "Hot --.-C  |  Headroom --C".into()),
            ),
            ("GPU & RENDERER", gpu_primary, gpu_t.map(|t| semantic_temp_text(p, t)).unwrap_or(p.text_primary), gpu_sub),
            (
                if chg_st.is_external_power() { "BATTERY POWER (NET)" } else { "BATTERY POWER" },
                pwr_v.map(|w| format!("{:>5.2} W", w)).unwrap_or_else(|| " -.-- W".into()),
                if chg_st.is_external_power() { WARNING } else { p.text_primary },
                pwr_sub,
            ),
            (
                "MEMORY & SWAP",
                latest.map(|s| {
                    let pct = if s.memory.total_mb > 0.0 { (s.memory.used_mb / s.memory.total_mb) * 100.0 } else { 0.0 };
                    format!("{:>4.1}/{:.1} GB ({:>2.0}%)", s.memory.used_mb / 1024.0, s.memory.total_mb / 1024.0, pct)
                }).unwrap_or_else(|| "--.-/--.- GB (--%)".into()),
                p.text_primary,
                latest.map(|s| {
                    let pss = s.app_ram_mb.map(|v| format!("{:>4.0} MB", v)).unwrap_or_else(|| "---- MB".into());
                    format!("ZRAM {:>4.1} GB  |  PSS {}", s.memory.swap_used_mb / 1024.0, pss)
                }).unwrap_or_else(|| "ZRAM --.- GB  |  PSS ---- MB".into()),
            ),
        ];

        for chunk in strip.chunks(if wide { 4 } else { 2 }) {
            ui.columns(chunk.len(), |cols| {
                for (i, (lbl, val, col, sub)) in chunk.iter().enumerate() {
                    cols[i].label(RichText::new(*lbl).color(p.text_muted).size(10.0).strong());
                    cols[i].label(RichText::new(val).monospace().color(*col).size(20.0).strong());
                    cols[i].add(egui::Label::new(RichText::new(sub).monospace().color(p.text_secondary).size(11.0)).truncate());
                }
            });
            if !wide { ui.add_space(6.0); }
        }
    }

    fn ui_sensors_graphs(&self, ui: &mut egui::Ui, p: Palette, wide: bool, mmode: SensorMetricMode) {
        let (win_f, latest_t, slice) = self.slice_window();

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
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
                            let tmp_v = (ca.temp.count > 0).then(|| ca.temp.pick(mmode));
                            let t_col = tmp_v.map(|t| semantic_temp_text(p, t)).unwrap_or(p.text_muted);

                            Self::card_frame(p, 10, None).show(col_ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(format!("CPU{}", cid)).monospace().color(p.text_primary).strong().size(13.0));
                                    ui.label(RichText::new(format!("{:>3.0}%", load_v)).monospace().color(p.text_secondary).size(12.0));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        let ts = tmp_v.map(|t| format!("{:>4.1}C (pk {:>2.0})", t, ca.temp.max)).unwrap_or_else(|| "--.-C (pk --)".into());
                                        ui.label(RichText::new(ts).monospace().color(t_col).strong().size(11.5));
                                    });
                                });
                                ui.label(RichText::new(format!("{:>4} MHz  ·  Avg {:>2.0}% / {:>4.1}C", mhz_v, ca.load.avg(), ca.temp.avg())).monospace().color(p.text_muted).size(10.5));
                                ui.add_space(4.0);

                                let load_pts: PlotPoints = slice.iter().filter_map(|s| s.cores.get(cid).map(|cm| [s.timestamp - latest_t, cm.load_pct as f64])).collect();
                                let temp_pts: PlotPoints = slice.iter().filter_map(|s| s.cores.get(cid).and_then(|cm| cm.temp_c.map(|t| [s.timestamp - latest_t, t as f64]))).collect();
                                Self::locked_plot(format!("core_plot_{}", cid), 86.0, win_f, (0.0, 105.0), "", 1, false).show(ui, |plot_ui| {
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

            // GPU Per-Zone Graph (tight dynamic Y-range)
            let gpu_palette = [p.series_a, p.series_b, p.series_c, p.series_d, p.series_e, p.series_f];
            let gpu_keys: Vec<String> = if self.gpu_agg.is_empty() {
                ["GPU0", "GPU1", "GPU2", "GPU3"].into_iter().map(String::from).collect()
            } else {
                self.gpu_agg.keys().cloned().collect()
            };
            let (gpu_lo, gpu_hi) = dynamic_y_bounds(slice.iter().flat_map(|s| s.gpu_temps.values().copied()));
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("GPU ZONE TEMPS").color(p.text_muted).strong().size(11.0));
                ui.add_space(8.0);
                for (i, gk) in gpu_keys.iter().enumerate() {
                    let val = self.gpu_agg.get(gk).filter(|a| a.count > 0).map(|a| a.pick(mmode));
                    let txt = val.map(|v| format!("● {} {:>4.1}C", gk, v)).unwrap_or_else(|| format!("● {} --.-C", gk));
                    ui.label(RichText::new(txt).monospace().color(gpu_palette[i % gpu_palette.len()]).size(11.5));
                }
            });
            ui.add_space(4.0);
            Self::locked_plot("gpu_zones_plot", 175.0, win_f, (gpu_lo, gpu_hi), "C", 1, true).show(ui, |plot_ui| {
                for (i, gk) in gpu_keys.iter().enumerate() {
                    let pts: PlotPoints = slice.iter().filter_map(|s| s.gpu_temps.get(gk).map(|&t| [s.timestamp - latest_t, t as f64])).collect();
                    plot_ui.line(Line::new(pts).name(gk).color(gpu_palette[i % gpu_palette.len()]).width(1.9_f32));
                }
            });

            ui.add_space(12.0);
            Self::hairline(p, ui);
            ui.add_space(10.0);

            // SoC, NPU, DDR, Modem, Video, Camera, Skin & Battery Graph
            type Extractor = fn(&PerfSample) -> Option<f32>;
            let soc_specs: [(&str, Color32, f32, Option<f32>, Extractor); 7] = [
                ("Skin", p.series_a, 2.0, self.agg_pick("skin_temp", mmode), |s| s.skin_temp_c),
                ("Batt", p.series_b, 1.9, self.agg_pick("batt_temp", mmode), |s| s.battery_temp_c),
                ("NPU", p.series_c, 1.8, self.npu_agg.values().filter(|a| a.count > 0).map(|a| a.pick(mmode)).reduce(f32::max), |s| s.npu_temps.values().copied().reduce(f32::max)),
                ("DDR", p.series_d, 1.7, self.extra_agg.get("DDR").filter(|a| a.count > 0).map(|a| a.pick(mmode)), |s| s.extra_temps.get("DDR").copied()),
                ("Modem", p.series_e, 1.7, self.extra_agg.get("Modem").filter(|a| a.count > 0).map(|a| a.pick(mmode)), |s| s.extra_temps.get("Modem").copied()),
                ("Video", p.series_f, 1.6, self.extra_agg.get("Video").filter(|a| a.count > 0).map(|a| a.pick(mmode)), |s| s.extra_temps.get("Video").copied()),
                ("Cam", p.series_d, 1.6, self.extra_agg.get("Cam").filter(|a| a.count > 0).map(|a| a.pick(mmode)), |s| s.extra_temps.get("Cam").copied()),
            ];
            let (soc_lo, soc_hi) = dynamic_y_bounds(slice.iter().flat_map(|s| soc_specs.iter().filter_map(move |sp| (sp.4)(s))));
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("SOC · NPU · DDR · MODEM · SKIN · BATTERY").color(p.text_muted).strong().size(11.0));
                ui.add_space(8.0);
                for (lbl, col, _, val, _) in &soc_specs {
                    let t = val.map(|v| format!("● {} {:>4.1}C", lbl, v)).unwrap_or_else(|| format!("● {} --.-C", lbl));
                    ui.label(RichText::new(t).monospace().color(*col).size(11.5));
                }
            });
            ui.add_space(4.0);
            Self::locked_plot("soc_extras_plot", 175.0, win_f, (soc_lo, soc_hi), "C", 1, true).show(ui, |plot_ui| {
                for (lbl, col, w, _, extract) in &soc_specs {
                    let pts: PlotPoints = slice.iter().filter_map(|s| extract(s).map(|t| [s.timestamp - latest_t, t as f64])).collect();
                    plot_ui.line(Line::new(pts).name(*lbl).color(*col).width(*w));
                }
            });
            ui.add_space(10.0);
        });
    }

    fn ui_sensors_thermal_map(&self, ui: &mut egui::Ui, p: Palette, latest: Option<&PerfSample>, mmode: SensorMetricMode) {
        let cpu_src = latest.map(|s| s.cpu_temp_source).unwrap_or(SensorSource::Unavailable);
        let gpu_src = latest.map(|s| s.gpu_temp_source).unwrap_or(SensorSource::Unavailable);

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let cpu_cores: Vec<_> = self.core_agg.iter().enumerate().filter(|(_, c)| c.temp.count > 0).map(|(i, c)| (format!("CPU{}", i), c.temp)).collect();
            let cpu_clusters = active_zones(&self.cpu_cluster_agg);
            let gpu_zones = active_zones(&self.gpu_agg);
            let npu_zones = active_zones(&self.npu_agg);
            let soc_zones = active_zones(&self.extra_agg);
            let ext_zones: Vec<_> = [("skin_temp", "Chassis / Skin"), ("batt_temp", "Battery Cell")]
                .into_iter()
                .filter_map(|(k, lbl)| self.sensor_agg.get(k).filter(|a| a.count > 0).map(|a| (lbl.to_string(), *a)))
                .collect();

            let groups = [
                ("tmap_cpu_cores", "CPU CORES", Some(cpu_src), cpu_cores.as_slice()),
                ("tmap_cpu_clusters", "CPU CLUSTERS", None, cpu_clusters.as_slice()),
                ("tmap_gpu_zones", "GPU ZONES", Some(gpu_src), gpu_zones.as_slice()),
                ("tmap_npu_zones", "NPU / AI ACCELERATOR", None, npu_zones.as_slice()),
                ("tmap_soc_zones", "SOC SUBSYSTEMS", None, soc_zones.as_slice()),
                ("tmap_ext_zones", "CHASSIS & BATTERY", None, ext_zones.as_slice()),
            ];

            let hottest = groups
                .iter()
                .flat_map(|g| g.3.iter())
                .max_by(|a, b| a.1.pick(mmode).partial_cmp(&b.1.pick(mmode)).unwrap_or(std::cmp::Ordering::Equal))
                .map(|(n, a)| (n.as_str(), a.pick(mmode)));
            let (diag_title, diag_col) = match hottest {
                Some((n, t)) if t >= 75.0 => (format!("THROTTLING RISK: {} at {:.1} C", n, t), DANGER),
                Some((n, t)) if t >= 60.0 => (format!("ELEVATED LOAD: Hottest {} at {:.1} C (Headroom {:.0} C)", n, t, (85.0 - t).max(0.0)), WARNING),
                Some((n, t)) => (format!("NORMAL THERMAL MARGIN: Hottest {} at {:.1} C", n, t), SUCCESS),
                None => ("Start Monitor to read thermal sensors.".into(), p.text_muted),
            };
            ui.label(RichText::new(diag_title).color(diag_col).strong().size(13.0));
            ui.add_space(10.0);

            let draw_group = |ui: &mut egui::Ui, id: &str, title: &str, badge: Option<SensorSource>, rows: &[(String, MetricAgg)], bw: f32| {
                if rows.is_empty() { return; }
                Self::card_frame(p, 12, None).show(ui, |ui| {
                    ui.set_min_width((ui.available_width() - 2.0).max(200.0));
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(title).color(p.text_muted).strong().size(10.5));
                        if let Some(src) = badge { Self::source_badge(p, ui, src); }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let peak = rows.iter().map(|(_, a)| a.pick(mmode)).fold(0.0f32, f32::max);
                            ui.label(RichText::new(format!("Max {:>4.1}C", peak)).monospace().color(semantic_temp_text(p, peak)).size(10.5));
                        });
                    });
                    ui.add_space(6.0);
                    egui::Grid::new(id).striped(true).num_columns(5).spacing([10.0, 5.5]).show(ui, |ui| {
                        for (w, h, al) in [(110.0, "Sensor", egui::Align::Min), (bw, "Thermal Level", egui::Align::Min), (54.0, "Cur", egui::Align::Max), (54.0, "Avg", egui::Align::Max), (54.0, "Peak", egui::Align::Max)] {
                            Self::fixed_cell(ui, w, RichText::new(h).color(p.text_muted).size(10.5).strong(), al);
                        }
                        ui.end_row();
                        for (name, agg) in rows {
                            let v = agg.pick(mmode);
                            Self::fixed_cell(ui, 110.0, RichText::new(name).monospace().color(p.text_primary).strong().size(12.0), egui::Align::Min);
                            ui.add(egui::ProgressBar::new((v / 100.0).clamp(0.0, 1.0)).desired_width(bw).desired_height(9.0).fill(semantic_temp_bar(v)));
                            Self::fixed_cell(ui, 54.0, RichText::new(format!("{:>5.1}C", agg.cur)).monospace().color(semantic_temp_text(p, agg.cur)).strong().size(12.0), egui::Align::Max);
                            Self::fixed_cell(ui, 54.0, RichText::new(format!("{:>5.1}C", agg.avg())).monospace().color(p.text_secondary).size(11.5), egui::Align::Max);
                            Self::fixed_cell(ui, 54.0, RichText::new(format!("{:>5.1}C", agg.max)).monospace().color(semantic_temp_text(p, agg.max)).strong().size(11.5), egui::Align::Max);
                            ui.end_row();
                        }
                    });
                });
                ui.add_space(10.0);
            };

            if groups.iter().any(|g| !g.3.is_empty()) {
                if ui.available_width() >= 980.0 {
                    let col_w = (ui.available_width() / 2.0 - 360.0).clamp(90.0, 290.0);
                    ui.scope(|ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;
                        ui.columns(2, |cols| {
                            for g in &groups[..3] { draw_group(&mut cols[0], g.0, g.1, g.2, g.3, col_w); }
                            for g in &groups[3..] { draw_group(&mut cols[1], g.0, g.1, g.2, g.3, col_w); }
                        });
                    });
                } else {
                    let bw = (ui.available_width() - 360.0).clamp(110.0, 460.0);
                    for g in &groups { draw_group(ui, g.0, g.1, g.2, g.3, bw); }
                }
            }
        });
    }

    fn ui_sensors_grid(&self, ui: &mut egui::Ui, p: Palette, latest: Option<&PerfSample>, wide: bool, mmode: SensorMetricMode) {
        let ultra_wide = ui.available_width() >= 1220.0;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if ultra_wide {
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.x = 24.0;
                    ui.columns(3, |cols| {
                        self.ui_sensors_cpu_mem(&mut cols[0], p, latest, mmode);
                        self.ui_sensors_soc_zones(&mut cols[1], p, latest);
                        self.ui_sensors_power_meta(&mut cols[2], p, latest, mmode);
                    });
                });
            } else if wide {
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.x = 22.0;
                    ui.columns(2, |cols| {
                        self.ui_sensors_cpu_mem(&mut cols[0], p, latest, mmode);
                        self.ui_sensors_soc_zones(&mut cols[1], p, latest);
                        cols[1].add_space(18.0);
                        Self::hairline(p, &mut cols[1]);
                        cols[1].add_space(14.0);
                        self.ui_sensors_power_meta(&mut cols[1], p, latest, mmode);
                    });
                });
            } else {
                self.ui_sensors_cpu_mem(ui, p, latest, mmode);
                ui.add_space(18.0);
                Self::hairline(p, ui);
                ui.add_space(14.0);
                self.ui_sensors_soc_zones(ui, p, latest);
                ui.add_space(18.0);
                Self::hairline(p, ui);
                ui.add_space(14.0);
                self.ui_sensors_power_meta(ui, p, latest, mmode);
            }
        });
    }

    fn ui_sensors_cpu_mem(&self, ui: &mut egui::Ui, p: Palette, latest: Option<&PerfSample>, mmode: SensorMetricMode) {
        let cpu_src = latest.map(|s| s.cpu_temp_source).unwrap_or(SensorSource::Unavailable);
        let show_all = mmode == SensorMetricMode::All;
        let mode_hdr = match mmode {
            SensorMetricMode::Live => "Live",
            SensorMetricMode::Avg => "Avg",
            SensorMetricMode::Peak => "Peak",
            SensorMetricMode::All => "Cur / Avg / Peak",
        };
        let avail = (ui.available_width() - 8.0).max(400.0);
        let w_core = (avail * 0.105).clamp(46.0, 58.0);
        let w_load = (avail * 0.105).clamp(48.0, 60.0);
        let w_bar = (avail * 0.21).clamp(88.0, 128.0);
        let w_clk = (avail * 0.22).clamp(96.0, 120.0);
        let w_tmp = (avail * 0.34).clamp(154.0, 184.0);
        let tbl_w = w_core + w_load + w_bar + w_clk + w_tmp + 56.0;

        ui.horizontal(|ui| {
            ui.label(RichText::new("CPU PER-CORE TELEMETRY (CPU0 - CPU7)").color(p.text_muted).strong().size(11.0));
            Self::source_badge(p, ui, cpu_src);
        });
        ui.add_space(8.0);
        egui::Grid::new("cpu_cores_grid").striped(true).num_columns(5).spacing([14.0, 8.5]).show(ui, |ui| {
            for (w, h, al) in [(w_core, "Core", egui::Align::Min), (w_load, "Load", egui::Align::Max), (w_bar, "Utilization", egui::Align::Min), (w_clk, "Clock (MHz)", egui::Align::Max), (w_tmp, mode_hdr, egui::Align::Max)] {
                Self::fixed_cell(ui, w, RichText::new(h).color(p.text_muted).size(11.0).strong(), al);
            }
            ui.end_row();
            for (i, &ca) in self.core_agg.iter().enumerate() {
                let load = if ca.load.count > 0 { ca.load.pick(mmode) } else { 0.0 };
                let cur_m = if ca.mhz.count > 0 { ca.mhz.pick(mmode) as u32 } else { 0 };
                let max_m = latest.and_then(|s| s.cores.get(i)).map(|x| x.max_mhz).unwrap_or(0);
                Self::fixed_cell(ui, w_core, RichText::new(format!("CPU{}", i)).monospace().color(p.text_primary).strong().size(12.5), egui::Align::Min);
                Self::fixed_cell(ui, w_load, RichText::new(format!("{:>3.0}%", load)).monospace().color(p.text_primary).size(12.5), egui::Align::Max);
                ui.add(egui::ProgressBar::new(load / 100.0).desired_width(w_bar).desired_height(9.0).fill(semantic_load_bar(p, load)));
                Self::fixed_cell(ui, w_clk, RichText::new(format!("{:>4}/{:<4}", cur_m, max_m)).monospace().color(p.text_secondary).size(12.0), egui::Align::Max);
                let (t_str, t_col) = if ca.temp.count > 0 {
                    let tv = ca.temp.pick(mmode);
                    let s = if show_all { format!("{:>4.1} / {:>4.1} / {:>3.0}C", ca.temp.cur, ca.temp.avg(), ca.temp.max) } else { format!("{:>5.1} C", tv) };
                    (s, semantic_temp_text(p, tv))
                } else {
                    ((if show_all { "--.- / --.- / --C" } else { " --.- C" }).into(), p.text_muted)
                };
                Self::fixed_cell(ui, w_tmp, RichText::new(t_str).monospace().color(t_col).strong().size(12.0), egui::Align::Max);
                ui.end_row();
            }
        });

        if !self.cpu_cluster_agg.is_empty() && cpu_src == SensorSource::ClusterZone {
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("CPU Cluster Sensors (no per-core HAL):").color(p.text_muted).size(11.0));
                for (k, a) in &self.cpu_cluster_agg {
                    let tv = a.pick(mmode);
                    ui.label(RichText::new(format!("{} {:.1}C", k, tv)).monospace().color(semantic_temp_text(p, tv)).strong().size(11.5));
                }
            });
        }

        ui.add_space(18.0);
        Self::hairline(p, ui);
        ui.add_space(14.0);
        ui.label(RichText::new("MEMORY, CACHE & ZRAM BREAKDOWN").color(p.text_muted).strong().size(11.0));
        ui.add_space(8.0);
        let Some(s) = latest else {
            ui.label(RichText::new("Start Monitor to read memory.").color(p.text_muted).size(12.5));
            return;
        };
        let m = &s.memory;
        let pct = if m.total_mb > 0.0 { m.used_mb / m.total_mb } else { 0.0 };
        let w_ml = (avail * 0.46).clamp(185.0, 235.0);
        let w_mv = (avail * 0.50).clamp(215.0, 265.0);
        egui::Grid::new("mem_grid").striped(true).num_columns(2).spacing([20.0, 8.5]).show(ui, |ui| {
            for (lbl, val, bold) in [
                ("RAM Used / Total", format!("{:>5.2} / {:.2} GB ({:>2.0}%)", m.used_mb / 1024.0, m.total_mb / 1024.0, pct * 100.0), true),
                ("Available / Free", format!("{:>5.2} GB (Free {:>4.0} MB)", m.available_mb / 1024.0, m.free_mb), false),
                ("Page Cache / Buffers", format!("{:>5.2} GB (Buf {:>4.0} MB)", m.cached_mb / 1024.0, m.buffers_mb), false),
                ("ZRAM Swap Used / Total", format!("{:>5.2} / {:.2} GB", m.swap_used_mb / 1024.0, m.swap_total_mb / 1024.0), false),
                ("Game Total PSS (All Procs)", s.app_ram_mb.map(|v| format!("{:>6.1} MB", v)).unwrap_or_else(|| "  --.- MB".into()), true),
                ("GPU Memory (VRAM)", s.gpu_vram_mb.map(|v| format!("{:>6.1} MB", v)).unwrap_or_else(|| "  --.- MB".into()), true),
            ] {
                Self::fixed_cell(ui, w_ml, RichText::new(lbl).color(p.text_secondary).size(12.0), egui::Align::Min);
                let mut rt = RichText::new(val).monospace().color(p.text_primary).size(12.5);
                if bold { rt = rt.strong(); }
                Self::fixed_cell(ui, w_mv, rt, egui::Align::Max);
                ui.end_row();
            }
        });
        ui.add_space(10.0);
        ui.add(egui::ProgressBar::new(pct).desired_width(tbl_w.min(avail)).desired_height(10.0).fill(semantic_load_bar(p, pct * 100.0)).show_percentage());
    }

    fn ui_sensors_soc_zones(&self, ui: &mut egui::Ui, p: Palette, latest: Option<&PerfSample>) {
        let gpu_src = latest.map(|s| s.gpu_temp_source).unwrap_or(SensorSource::Unavailable);
        let avail = (ui.available_width() - 8.0).max(320.0);
        let w_z = (avail * 0.31).clamp(108.0, 152.0);
        let w_v = (avail * 0.20).clamp(74.0, 98.0);

        ui.horizontal(|ui| {
            ui.label(RichText::new("GPU · NPU · SOC SUBSYSTEM SENSORS").color(p.text_muted).strong().size(11.0));
            Self::source_badge(p, ui, gpu_src);
        });
        ui.add_space(8.0);
        egui::Grid::new("soc_zones_grid").striped(true).num_columns(4).spacing([16.0, 7.5]).show(ui, |ui| {
            Self::fixed_cell(ui, w_z, RichText::new("Zone").color(p.text_muted).size(11.0).strong(), egui::Align::Min);
            for h in ["Current", "Avg", "Peak"] {
                Self::fixed_cell(ui, w_v, RichText::new(h).color(p.text_muted).size(11.0).strong(), egui::Align::Max);
            }
            ui.end_row();
            let mut any_row = false;
            for (title, map) in [("GPU ZONES", &self.gpu_agg), ("NPU / AI", &self.npu_agg), ("SOC SUBSYSTEMS", &self.extra_agg)] {
                if map.is_empty() { continue; }
                any_row = true;
                Self::fixed_cell(ui, w_z, RichText::new(title).color(p.text_muted).strong().size(10.0), egui::Align::Min);
                for _ in 0..3 { Self::fixed_cell(ui, w_v, RichText::new("").size(10.0), egui::Align::Max); }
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
                    for _ in 0..3 { Self::fixed_cell(ui, w_v, RichText::new(" --.- C").monospace().color(p.text_muted).size(12.5), egui::Align::Max); }
                    ui.end_row();
                }
            }
        });
    }

    fn ui_sensors_power_meta(&self, ui: &mut egui::Ui, p: Palette, latest: Option<&PerfSample>, mmode: SensorMetricMode) {
        let cpu_src = latest.map(|s| s.cpu_temp_source).unwrap_or(SensorSource::Unavailable);
        let gpu_src = latest.map(|s| s.gpu_temp_source).unwrap_or(SensorSource::Unavailable);
        let pwr_src = latest.map(|s| s.power_source).unwrap_or(SensorSource::Unavailable);
        let chg_st = latest.map(|s| s.charging_state).unwrap_or(ChargingState::Unknown);

        let avail = (ui.available_width() - 8.0).max(380.0);
        let w_lbl = (avail * 0.31).clamp(138.0, 174.0);
        let w_cur = (avail * 0.175).clamp(78.0, 98.0);
        let w_avg = (avail * 0.175).clamp(78.0, 98.0);
        let w_mm = (avail * 0.30).clamp(136.0, 172.0);

        ui.horizontal(|ui| {
            ui.label(RichText::new("BATTERY POWER & THERMALS").color(p.text_muted).strong().size(11.0));
            Self::source_badge(p, ui, pwr_src);
            if chg_st != ChargingState::Unknown {
                let col = if chg_st.is_external_power() { WARNING } else { SUCCESS };
                ui.label(RichText::new(chg_st.label()).monospace().color(col).size(10.5).strong());
            }
        });
        ui.add_space(8.0);
        egui::Grid::new("pwr_grid").striped(true).num_columns(4).spacing([14.0, 8.0]).show(ui, |ui| {
            for (w, h, al) in [(w_lbl, "Sensor", egui::Align::Min), (w_cur, "Current", egui::Align::Max), (w_avg, "Avg", egui::Align::Max), (w_mm, "Min / Peak", egui::Align::Max)] {
                Self::fixed_cell(ui, w, RichText::new(h).color(p.text_muted).size(11.0).strong(), al);
            }
            ui.end_row();
            for (k, label, unit, is_temp) in [
                ("power_w", "Battery Power", "W", false),
                ("current_ma", "Battery Current", "mA", false),
                ("voltage_v", "Battery Voltage", "V", false),
                ("skin_temp", "Chassis / Skin Temp", "C", true),
                ("batt_temp", "Battery Temp (Live)", "C", true),
                ("cpu_peak", "CPU Hottest Zone", "C", true),
                ("gpu_peak", "GPU Hottest Zone", "C", true),
            ] {
                Self::fixed_cell(ui, w_lbl, RichText::new(label).color(p.text_secondary).size(12.0), egui::Align::Min);
                match self.sensor_agg.get(k).copied().filter(|a| a.count > 0) {
                    Some(a) => {
                        let v = a.pick(mmode);
                        let col = if is_temp { semantic_temp_text(p, v) } else { p.text_primary };
                        Self::fixed_cell(ui, w_cur, RichText::new(fmt_sensor_val(v, unit)).monospace().color(col).strong().size(12.5), egui::Align::Max);
                        Self::fixed_cell(ui, w_avg, RichText::new(fmt_sensor_val(a.avg(), unit)).monospace().color(p.text_secondary).size(12.0), egui::Align::Max);
                        Self::fixed_cell(ui, w_mm, RichText::new(format!("{} / {}", fmt_sensor_val(a.min, unit).trim(), fmt_sensor_val(a.max, unit).trim())).monospace().color(p.text_muted).size(11.5), egui::Align::Max);
                    }
                    None => {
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
        let gpu_load_src = if latest.and_then(|s| s.gpu_util_pct).is_some() { SensorSource::SysfsDirect } else { SensorSource::Unavailable };
        egui::Grid::new("prov_grid").striped(true).num_columns(2).spacing([16.0, 7.5]).show(ui, |ui| {
            for (lbl, src) in [
                ("CPU Thermal Zones", cpu_src),
                ("GPU Thermal Zones", gpu_src),
                ("Battery Fuel Gauge", pwr_src),
                ("GPU Utilization (sysfs)", gpu_load_src),
            ] {
                Self::fixed_cell(ui, 178.0, RichText::new(lbl).color(p.text_secondary).size(12.0), egui::Align::Min);
                ui.horizontal(|ui| {
                    Self::source_badge(p, ui, src);
                    ui.add_space(4.0);
                    ui.label(RichText::new(src.label()).color(p.text_muted).size(11.5));
                });
                ui.end_row();
            }
        });
        if let Some(s) = latest.filter(|s| !s.active_layer.is_empty()) {
            ui.add_space(10.0);
            ui.add(egui::Label::new(RichText::new(format!("SurfaceFlinger: {}", s.active_layer)).monospace().color(p.text_muted).size(11.0)).truncate());
        }
    }
}
