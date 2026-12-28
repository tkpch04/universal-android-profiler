use crate::app::UapApp;
use crate::telemetry::ChargingState;
use crate::theme::{DANGER, POCO_YELLOW, SUCCESS, WARNING};
use eframe::egui::{self, Color32, RichText};
use egui_plot::{HLine, Line, LineStyle, PlotPoints, Points};

impl UapApp {
    pub(crate) fn ui_monitor(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        self.ui_telemetry_toolbar(ui, "Live Monitor");
        let latest = self.perf_samples.last().cloned();
        let sum = self.perf_summary.clone();

        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(!self.perf_samples.is_empty(), Self::subtle_button(p, "Pin Baseline")).clicked() {
                self.baseline_summary = Some(sum.clone());
                self.status_text = format!("Baseline pinned ({} avg FPS).", sum.avg_fps);
            }
            if let Some(base) = self.baseline_summary.clone() {
                if ui.add(Self::subtle_button(p, "Clear")).clicked() {
                    self.baseline_summary = None;
                } else {
                    let dfps = sum.avg_fps - base.avg_fps;
                    let dlow = sum.low_1pct_fps - base.low_1pct_fps;
                    let fps_col = if dfps >= 0.0 { SUCCESS } else { DANGER };
                    ui.label(RichText::new(format!("vs Baseline:  FPS {:+.1}  ·  1% Low {:+.1}", dfps, dlow)).monospace().color(fps_col).strong().size(11.0));
                    if let (Some(c1), Some(c0)) = (sum.peak_cpu_temp_c, base.peak_cpu_temp_c) {
                        let dt = c1 - c0;
                        ui.label(RichText::new(format!("·  CPU {:+.1}C", dt)).monospace().color(if dt <= 0.0 { SUCCESS } else { WARNING }).size(11.0));
                    }
                    if let (Some(p1), Some(p0)) = (sum.avg_power_w, base.avg_power_w) {
                        let dp = p1 - p0;
                        ui.label(RichText::new(format!("·  Power {:+.2}W", dp)).monospace().color(if dp <= 0.0 { SUCCESS } else { WARNING }).size(11.0));
                    }
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for sec in [600usize, 300, 180, 120, 60] {
                    if ui.add(self.segmented_btn(p, &format!("{}s", sec), self.cfg.chart_window_sec == sec)).clicked() {
                        self.cfg.chart_window_sec = sec;
                        let _ = self.cfg.save();
                    }
                }
                ui.label(RichText::new("Window:").color(p.text_muted).size(11.0));
            });
        });
        ui.add_space(6.0);

        let s = latest.as_ref();
        let opt_t = |v: Option<f32>| v.map(|t| format!("{:.1} C", t)).unwrap_or_else(|| "--".into());
        let opt_t_short = |v: Option<f32>| v.map(|t| format!("{:.1}C", t)).unwrap_or_else(|| "--".into());
        let fps_v = s.map(|x| if x.fps > 0.0 { format!("{:.1}", x.fps) } else { "IDLE".into() }).unwrap_or_else(|| "--".into());
        let ft_v = s.map(|x| if x.frame_time_ms > 0.0 { format!("{:.1} ms", x.frame_time_ms) } else { "-- ms".into() }).unwrap_or_else(|| "-- ms".into());
        let cpu_v = s.map(|x| format!("{:.0}% · {:.2} GHz", x.cpu_pct, x.cpu_max_mhz as f32 / 1000.0)).unwrap_or_else(|| "-- %".into());
        let pwr_v = s.and_then(|x| x.power_w).map(|w| format!("{:.2} W", w)).unwrap_or_else(|| "-- W".into());
        let fpw = sum.fps_per_watt.map(|e| format!(" · {:.1} FPS/W", e)).unwrap_or_default();
        let ram_v = s.map(|x| format!("{:.1} / {:.1} GB", x.ram_used_mb / 1024.0, x.ram_total_mb / 1024.0)).unwrap_or_else(|| "-- GB".into());
        let app_r = s.and_then(|x| x.app_ram_mb).map(|m| format!("{:.0} MB", m)).unwrap_or_else(|| "-- MB".into());

        let fps_col = match s.map(|x| x.fps) {
            Some(f) if f > 0.0 && f < 45.0 => DANGER,
            Some(f) if f > 0.0 && f < 58.0 => WARNING,
            Some(f) if f > 0.0 => POCO_YELLOW,
            _ => p.text_primary,
        };
        let ext_pwr = s.map(|x| x.charging_state).unwrap_or(ChargingState::Unknown).is_external_power();
        let wide_kpi = ui.available_width() >= 780.0;

        let kpis: [(&str, &str, Color32, f32, String); 5] = [
            ("LIVE FPS", &fps_v, fps_col, if wide_kpi { 22.0 } else { 20.0 }, format!("Avg {} · 1% {} · Pk {}", sum.avg_fps, sum.low_1pct_fps, sum.max_fps)),
            ("FRAME PACING", &ft_v, p.text_primary, if wide_kpi { 22.0 } else { 20.0 }, format!("P99 {}ms · Miss {} · Jk {}", sum.p99_frame_time_ms, sum.total_missed_frames, sum.total_janks)),
            ("CPU & CLOCK", &cpu_v, p.text_primary, if wide_kpi { 19.0 } else { 17.5 }, format!("CPU {} · GPU {}", opt_t(s.and_then(|x| x.cpu_temp_c)), opt_t(s.and_then(|x| x.gpu_temp_c)))),
            (if ext_pwr { "BATTERY POWER (NET)" } else { "BATTERY POWER" }, &pwr_v, if ext_pwr { WARNING } else { p.text_primary }, if wide_kpi { 22.0 } else { 19.0 }, format!("Skin {} · Batt {}{}", opt_t(s.and_then(|x| x.skin_temp_c)), opt_t(s.and_then(|x| x.battery_temp_c)), fpw)),
            ("MEMORY", &ram_v, p.text_primary, if wide_kpi { 19.0 } else { 17.5 }, format!("Game PSS: {}", app_r)),
        ];
        let draw_kpi = |ui: &mut egui::Ui, item: &(&str, &str, Color32, f32, String)| {
            ui.label(RichText::new(item.0).color(p.text_muted).size(9.5).strong());
            ui.label(RichText::new(item.1).monospace().color(item.2).size(item.3).strong());
            ui.label(RichText::new(&item.4).monospace().color(p.text_secondary).size(10.5));
        };
        if wide_kpi {
            ui.columns(5, |cols| for (i, k) in kpis.iter().enumerate() { draw_kpi(&mut cols[i], k); });
        } else {
            ui.columns(3, |cols| for (i, k) in kpis[..3].iter().enumerate() { draw_kpi(&mut cols[i], k); });
            ui.add_space(6.0);
            ui.columns(2, |cols| for (i, k) in kpis[3..].iter().enumerate() { draw_kpi(&mut cols[i], k); });
        }

        ui.add_space(8.0);
        Self::hairline(p, ui);
        ui.add_space(8.0);

        let (win_f, latest_t, slice) = self.slice_window();
        let each_h = ((ui.available_height().max(240.0) - 76.0) / 3.0).max(70.0);

        let chart_hdr = |ui: &mut egui::Ui, title: &str, items: &[(&str, Color32, bool)]| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).color(p.text_muted).size(11.5).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for (i, (txt, col, bold)) in items.iter().enumerate() {
                        if i > 0 { ui.add_space(10.0); }
                        let mut rt = RichText::new(*txt).monospace().color(*col).size(11.0);
                        if *bold { rt = rt.strong(); }
                        ui.label(rt);
                    }
                });
            });
        };

        // Chart 1: FPS
        let jk_s = format!("Janks {}", sum.total_janks);
        let low_s = format!("1% Low {}", sum.low_1pct_fps);
        let avg_s = format!("Avg {}", sum.avg_fps);
        let fps_s = format!("● FPS {}", fps_v);
        chart_hdr(ui, "FPS", &[
            (&jk_s, if sum.total_janks > 0 { DANGER } else { p.text_muted }, false),
            (&low_s, p.text_secondary, false),
            (&avg_s, p.text_secondary, false),
            (&fps_s, POCO_YELLOW, true),
        ]);
        let fps_pts: PlotPoints = slice.iter().map(|x| [x.timestamp - latest_t, x.fps as f64]).collect();
        let jank_pts: PlotPoints = slice.iter().filter(|x| x.jank_count > 0 || x.big_jank_count > 0).map(|x| [x.timestamp - latest_t, x.fps as f64]).collect();
        Self::locked_plot("plot_fps", each_h, win_f, (0.0, 125.0), "", 1, true).show(ui, |plot_ui| {
            plot_ui.hline(HLine::new(120.0).color(p.border_strong).style(LineStyle::dashed_dense()));
            plot_ui.hline(HLine::new(60.0).color(p.border).style(LineStyle::dashed_dense()));
            plot_ui.line(Line::new(fps_pts).name("FPS").color(POCO_YELLOW).width(2.0_f32).fill(0.0_f32));
            plot_ui.points(Points::new(jank_pts).name("Jank FPS").color(DANGER).radius(3.5_f32));
        });
        ui.add_space(6.0);

        // Chart 2: CPU & SoC Thermals
        let gt_s = format!("● GPU {}", opt_t_short(s.and_then(|x| x.gpu_temp_c)));
        let ct_s = format!("● CPU {}", opt_t_short(s.and_then(|x| x.cpu_temp_c)));
        let ld_s = format!("● Load {}", s.map(|x| format!("{:.0}%", x.cpu_pct)).unwrap_or_else(|| "--".into()));
        chart_hdr(ui, "CPU & SoC Thermals", &[(&gt_s, p.series_d, false), (&ct_s, p.series_a, false), (&ld_s, p.series_b, true)]);
        let cpu_pts: PlotPoints = slice.iter().map(|x| [x.timestamp - latest_t, x.cpu_pct as f64]).collect();
        let ct_pts: PlotPoints = slice.iter().filter_map(|x| x.cpu_temp_c.map(|t| [x.timestamp - latest_t, t as f64])).collect();
        let gt_pts: PlotPoints = slice.iter().filter_map(|x| x.gpu_temp_c.map(|t| [x.timestamp - latest_t, t as f64])).collect();
        Self::locked_plot("plot_cpu", each_h, win_f, (0.0, 105.0), "", 1, true).show(ui, |plot_ui| {
            plot_ui.line(Line::new(cpu_pts).name("CPU %").color(p.series_b).width(1.8_f32).fill(0.0_f32));
            plot_ui.line(Line::new(ct_pts).name("CPU C").color(p.series_a).width(1.9_f32));
            plot_ui.line(Line::new(gt_pts).name("GPU C").color(p.series_d).width(1.7_f32));
        });
        ui.add_space(6.0);

        // Chart 3: Power & Skin/Battery Temps
        let bt_s = format!("● Batt {}", opt_t_short(s.and_then(|x| x.battery_temp_c)));
        let sk_s = format!("● Skin {}", opt_t_short(s.and_then(|x| x.skin_temp_c)));
        let pw_s = format!("● Power {}", s.and_then(|x| x.power_w).map(|w| format!("{:.2}W", w)).unwrap_or_else(|| "--".into()));
        chart_hdr(ui, "Power & Chassis Thermals", &[(&bt_s, p.series_c, false), (&sk_s, p.series_a, false), (&pw_s, p.series_b, true)]);
        let pw_pts: PlotPoints = slice.iter().filter_map(|x| x.power_w.map(|w| [x.timestamp - latest_t, w as f64])).collect();
        let sk_pts: PlotPoints = slice.iter().filter_map(|x| x.skin_temp_c.map(|t| [x.timestamp - latest_t, t as f64])).collect();
        let bt_pts: PlotPoints = slice.iter().filter_map(|x| x.battery_temp_c.map(|t| [x.timestamp - latest_t, t as f64])).collect();
        Self::locked_plot("plot_pwr", each_h, win_f, (0.0, 60.0), "", 2, true).show(ui, |plot_ui| {
            plot_ui.line(Line::new(pw_pts).name("Power W").color(p.series_b).width(1.8_f32).fill(0.0_f32));
            plot_ui.line(Line::new(sk_pts).name("Skin C").color(p.series_a).width(1.8_f32));
            plot_ui.line(Line::new(bt_pts).name("Batt C").color(p.series_c).width(1.7_f32));
        });
    }
}
