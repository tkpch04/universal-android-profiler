pub mod dashboard;
pub mod debloater_page;
pub mod misc;
pub mod monitor;
pub mod sensors;
pub mod toolbox;
pub mod tweaks_page;

use crate::app::UapApp;
use crate::telemetry::{thermal_status_name, PerfSample, SensorSource};
use crate::theme::{Palette, DANGER, POCO_YELLOW, SUCCESS, WARNING};
use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};
use egui_plot::Plot;
use std::sync::atomic::Ordering;

impl UapApp {
    pub(crate) fn draw_modal_scrim(&self, ctx: &egui::Context, id: &str) {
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


    pub(crate) fn hairline(p: Palette, ui: &mut egui::Ui) {
        let rect = ui.available_rect_before_wrap();
        let y = rect.top() + 1.0;
        ui.painter().line_segment(
            [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
            Stroke::new(1.0_f32, p.border),
        );
        ui.add_space(2.0);
    }

    pub(crate) fn section_label(p: Palette, ui: &mut egui::Ui, title: &str) {
        ui.label(RichText::new(title).color(p.text_muted).size(10.5).strong());
        ui.add_space(6.0);
    }

    pub(crate) fn accent_button(&self, text: &str) -> egui::Button<'_> {
        egui::Button::new(RichText::new(text).color(Color32::from_rgb(13, 14, 17)).strong().size(12.0))
            .fill(self.accent())
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(6))
    }

    pub(crate) fn subtle_button(p: Palette, text: &str) -> egui::Button<'_> {
        egui::Button::new(RichText::new(text).color(p.text_primary).size(12.0))
            .fill(p.bg_card)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(CornerRadius::same(6))
    }

    pub(crate) fn outline_button(p: Palette, text: &str, active: bool) -> egui::Button<'_> {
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

    pub(crate) fn danger_outline_button(text: &str) -> egui::Button<'_> {
        egui::Button::new(RichText::new(text).color(DANGER).strong().size(12.0))
            .fill(DANGER.linear_multiply(0.14))
            .stroke(Stroke::new(1.0_f32, DANGER.linear_multiply(0.5)))
            .corner_radius(CornerRadius::same(6))
    }

    pub(crate) fn segmented_btn(&self, p: Palette, label: &str, active: bool) -> egui::Button<'_> {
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

    pub(crate) fn ui_telemetry_toolbar(&mut self, ui: &mut egui::Ui, title: &str) {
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

    pub(crate) fn fixed_cell(ui: &mut egui::Ui, width: f32, text: RichText, align: egui::Align) {
        ui.allocate_ui_with_layout(
            Vec2::new(width, 21.0),
            egui::Layout::left_to_right(egui::Align::Center).with_main_align(align),
            |ui| {
                ui.add(egui::Label::new(text).truncate());
            },
        );
    }

    pub(crate) fn card_frame(p: Palette, margin: i8, border: Option<Color32>) -> egui::Frame {
        egui::Frame::NONE
            .fill(p.bg_card)
            .stroke(Stroke::new(1.0_f32, border.unwrap_or(p.border)))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(egui::Margin::same(margin))
    }

    pub(crate) fn source_badge(p: Palette, ui: &mut egui::Ui, src: SensorSource) {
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
    }

    pub(crate) fn slice_window(&self) -> (f64, f64, Vec<&PerfSample>) {
        let win_f = self.cfg.chart_window_sec.max(30) as f64;
        let latest_t = self.perf_samples.last().map(|s| s.timestamp).unwrap_or(0.0);
        let slice = self.perf_samples.iter().filter(|s| s.timestamp >= latest_t - win_f).collect();
        (win_f, latest_t, slice)
    }

    pub(crate) fn locked_plot<'a>(
        id: impl std::hash::Hash,
        height: f32,
        win_f: f64,
        y_range: (f64, f64),
        y_unit: &'static str,
        precision: usize,
        show_x_axis: bool,
    ) -> Plot<'a> {
        let x_edge_guard = -win_f + (win_f * 0.06);
        let mut plot = Plot::new(id)
            .height(height)
            .include_x(-win_f)
            .include_x(0.0)
            .include_y(y_range.0)
            .include_y(y_range.1)
            .show_grid(false)
            .show_x(false)
            .show_y(false)
            .show_axes([show_x_axis, true])
            .allow_drag(false)
            .allow_zoom(false)
            .allow_scroll(false)
            .allow_boxed_zoom(false)
            .allow_double_click_reset(false)
            .set_margin_fraction(Vec2::new(0.0, if y_unit.is_empty() { 0.02 } else { 0.04 }))
            .label_formatter(move |name, val| {
                if name.is_empty() {
                    String::new()
                } else {
                    format!("{}: {:.prec$}{}", name, val.y, y_unit, prec = precision)
                }
            });
        if show_x_axis {
            plot = plot.x_axis_formatter(move |mark, _| {
                if mark.value <= x_edge_guard { String::new() } else { format!("{:.0}s", mark.value) }
            });
        }
        if !y_unit.is_empty() {
            plot = plot.y_axis_formatter(move |mark, _| format!("{:.0}{}", mark.value, y_unit));
        }
        plot
    }
}
