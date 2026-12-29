#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod adb;
mod app;
mod config;
mod debloater;
mod report;
mod telemetry;
mod theme;
mod tweaks;
mod ui;

use adb::DeviceInfo;
use app::{BgMsg, ConfirmAction, NavTab, UapApp, WINDOW_TITLE};
use config::{APP_AUTHOR, APP_SHORT, APP_VERSION};
use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};
use std::sync::{atomic::Ordering, Arc};
use std::time::Duration;
use theme::{apply_windows_titlebar, DANGER, POCO_YELLOW, SUCCESS};
use tweaks::{build_tweak_commands, PRESETS, TWEAKS};

impl eframe::App for UapApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.titlebar_applied {
            self.titlebar_applied = apply_windows_titlebar(WINDOW_TITLE, self.cfg.dark_mode);
        }
        self.drain_bg();
        if self.pending_self_update_exit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if self.perf_running.load(Ordering::Relaxed)
            || self.busy
            || self.update_checking
            || self.update_installing
        {
            ctx.request_repaint_after(Duration::from_millis(250));
        } else {
            ctx.request_repaint_after(Duration::from_millis(900));
        }

        let p = self.pal();

        // Responsive Left Sidebar
        let sidebar_w = if ctx.screen_rect().width() < 1050.0 { 168.0 } else { 206.0 };
        egui::SidePanel::left("sidebar")
            .exact_width(sidebar_w)
            .resizable(false)
            .frame(egui::Frame::NONE.fill(p.bg_sidebar).stroke(Stroke::new(1.0_f32, p.border)).inner_margin(egui::Margin::same(14)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(APP_SHORT).color(p.text_primary).size(20.0).strong());
                    ui.add_space(4.0);
                    egui::Frame::NONE
                        .fill(p.bg_card)
                        .stroke(Stroke::new(1.0_f32, p.border))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(egui::Margin::symmetric(5, 1))
                        .show(ui, |ui| {
                            ui.label(RichText::new(format!("v{}", APP_VERSION)).monospace().color(p.text_muted).size(10.0));
                        });
                });
                ui.label(RichText::new("Universal Android Profiler").color(p.text_muted).size(10.5));
                ui.add_space(14.0);

                let navs = [
                    (NavTab::Dashboard, "Dashboard"),
                    (NavTab::Monitor, "Live Monitor"),
                    (NavTab::Sensors, "Hardware Sensors"),
                    (NavTab::Tweaks, "Tweaks & Gaming"),
                    (NavTab::Debloater, "Debloater"),
                    (NavTab::Toolbox, "Toolbox & ADB"),
                    (NavTab::Settings, "Settings"),
                    (NavTab::Log, "Activity Log"),
                    (NavTab::About, "About"),
                ];
                for (t, label) in navs {
                    let active = self.tab == t;
                    let w = ui.available_width();
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 32.0), egui::Sense::click());
                    if active {
                        ui.painter().rect_filled(rect, CornerRadius::same(6), p.bg_hover);
                        let bar = egui::Rect::from_min_max(
                            egui::pos2(rect.left(), rect.top() + 6.0),
                            egui::pos2(rect.left() + 3.0, rect.bottom() - 6.0),
                        );
                        ui.painter().rect_filled(bar, CornerRadius::same(2), self.accent());
                    } else if resp.hovered() {
                        ui.painter().rect_filled(rect, CornerRadius::same(6), p.bg_card);
                    }
                    let txt_col = if active { p.text_primary } else { p.text_secondary };
                    ui.painter().text(
                        egui::pos2(rect.left() + 14.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        label,
                        egui::FontId::proportional(13.0),
                        txt_col,
                    );
                    if resp.clicked() {
                        self.tab = t;
                    }
                    ui.add_space(2.0);
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.label(RichText::new(format!("by {}", APP_AUTHOR)).color(p.text_muted).size(10.0));
                    let col = if self.adb.adb_path.is_some() { SUCCESS } else { DANGER };
                    ui.label(RichText::new(format!("● {}", self.adb.short_path_label())).color(col).size(11.0));
                    ui.add_space(6.0);
                    let mode_lbl = if self.cfg.dark_mode { "Light Mode" } else { "Dark Mode" };
                    let mode_btn = Self::subtle_button(p, mode_lbl).min_size(Vec2::new(ui.available_width(), 28.0));
                    if ui.add(mode_btn).clicked() {
                        self.cfg.dark_mode = !self.cfg.dark_mode;
                        Self::apply_style(ctx, &self.cfg);
                        let _ = self.cfg.save();
                    }
                    ui.add_space(8.0);
                    Self::hairline(p, ui);
                });
            });

        // Bottom Status Bar (larger, high-contrast vivid semantic status in both Dark & Light mode)
        let st_lower = self.status_text.to_lowercase();
        let is_err = (st_lower.contains("failed") && !st_lower.contains("0 failed"))
            || st_lower.contains("error")
            || st_lower.contains("not found")
            || st_lower.contains("unauthorized")
            || st_lower.contains("disconnected");
        let is_ok = !is_err
            && (st_lower.contains("0 failed")
                || st_lower.contains("ok")
                || st_lower.contains("connected")
                || st_lower.contains("exported")
                || st_lower.contains("saved")
                || st_lower.contains("successfully")
                || st_lower.contains("complete")
                || st_lower.contains("pinned")
                || st_lower.contains("running")
                || st_lower.contains("restarted"));
        let is_dark = self.cfg.dark_mode;
        let (st_col, bar_col) = if self.busy {
            let c = if is_dark { POCO_YELLOW } else { Color32::from_rgb(180, 83, 9) };
            (c, POCO_YELLOW)
        } else if is_err {
            let c = if is_dark { Color32::from_rgb(248, 113, 113) } else { Color32::from_rgb(220, 38, 38) };
            (c, DANGER)
        } else if is_ok {
            let c = if is_dark { Color32::from_rgb(34, 197, 94) } else { Color32::from_rgb(21, 128, 61) };
            (c, SUCCESS)
        } else {
            (p.text_primary, self.accent())
        };

        egui::TopBottomPanel::bottom("footer")
            .exact_height(38.0)
            .frame(egui::Frame::NONE.fill(p.bg_sidebar).stroke(Stroke::new(1.0_f32, p.border)).inner_margin(egui::Margin::symmetric(16, 8)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("●").color(st_col).size(12.0));
                    ui.label(RichText::new(&self.status_text).color(st_col).strong().size(13.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add(egui::ProgressBar::new(self.progress).desired_width(180.0).desired_height(8.0).fill(bar_col));
                    });
                });
            });

        // Main Content Canvas
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(p.bg_main).inner_margin(egui::Margin::symmetric(24, 18)))
            .show(ctx, |ui| match self.tab {
                NavTab::Dashboard => self.ui_dashboard(ui),
                NavTab::Monitor => self.ui_monitor(ui),
                NavTab::Sensors => self.ui_sensors(ui),
                NavTab::Tweaks => self.ui_tweaks(ui),
                NavTab::Debloater => self.ui_debloater(ui),
                NavTab::Toolbox => self.ui_toolbox(ui),
                NavTab::Settings => self.ui_settings(ui, ctx),
                NavTab::Log => self.ui_log(ui),
                NavTab::About => self.ui_about(ui, ctx),
            });

        // Welcome & Setup Modal + Wireless QR Pairing Modal
        self.ui_welcome_modal(ctx);
        self.ui_qr_modal(ctx);

        // Confirmation Modal (with dimmed focus scrim)
        if let Some((title, body, _)) = self.confirm_modal.as_ref().map(|(t, b, _)| (t.clone(), b.clone(), ())) {
            let mut decision: Option<bool> = None;
            self.draw_modal_scrim(ctx, "confirm_backdrop_scrim");
            egui::Window::new(title)
                .order(egui::Order::Foreground)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(RichText::new(body).color(p.text_primary));
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if ui.add(self.accent_button("Confirm")).clicked() {
                            decision = Some(true);
                        }
                        if ui.add(Self::subtle_button(p, "Cancel")).clicked() {
                            decision = Some(false);
                        }
                    });
                });
            if let Some(yes) = decision {
                let action = self.confirm_modal.take().map(|(_, _, a)| a);
                if yes {
                    if let Some(act) = action {
                        match act {
                            ConfirmAction::RevertAll => {
                                self.active_preset = None;
                                let is_hyperos = self.adb.serial.is_none() || self.device_info.is_hyperos;
                                let mut steps = Vec::new();
                                for t in TWEAKS {
                                    if t.hyperos_only && !is_hyperos {
                                        continue;
                                    }
                                    for cmd in t.revert_commands {
                                        steps.push((format!("Revert {}", t.name), cmd.iter().map(|s| s.to_string()).collect()));
                                    }
                                }
                                self.run_batch(steps, "Revert All Defaults".into(), true);
                            }
                            ConfirmAction::ApplyPreset(name) => {
                                self.active_preset = Some(name.clone());
                                let hz = self.effective_target_hz();
                                let is_hyperos = self.adb.serial.is_none() || self.device_info.is_hyperos;
                                if let Some(pr) = PRESETS.iter().find(|x| x.name == name) {
                                    let mut steps = Vec::new();
                                    for t in TWEAKS {
                                        let on = (!t.hyperos_only || is_hyperos) && pr.tweaks.contains(&t.id);
                                        self.tweak_checked.insert(t.id.to_string(), on);
                                        if on {
                                            steps.extend(build_tweak_commands(t, hz, is_hyperos));
                                        }
                                    }
                                    self.run_batch(steps, format!("Preset: {}", name), true);
                                }
                            }
                            ConfirmAction::Debloat(mode, pkgs) => {
                                self.run_debloat(mode, pkgs);
                            }
                            ConfirmAction::Reboot(mode) => {
                                let adb = self.adb.clone();
                                let tx = self.tx.clone();
                                std::thread::spawn(move || {
                                    let res = adb.reboot(&mode);
                                    let _ = tx.send(BgMsg::Log(format!("[Reboot {}] {}", mode, res.combined())));
                                    let _ = tx.send(BgMsg::Status(format!("Rebooting ({})...", mode)));
                                });
                            }
                            ConfirmAction::ExitDevMode => {
                                self.stop_perf_monitor();
                                let adb = self.adb.clone();
                                let tx = self.tx.clone();
                                std::thread::spawn(move || {
                                    let _ = tx.send(BgMsg::Busy(true));
                                    let _ = tx.send(BgMsg::Status("Disabling Developer Options & ADB...".into()));
                                    let res = adb.exit_dev_mode();
                                    let _ = tx.send(BgMsg::Log(format!("[Exit Dev Mode] Disabled adb_wifi_enabled, development_settings_enabled & adb_enabled ({})", if res.ok { "OK" } else { "Sent" })));
                                    let _ = tx.send(BgMsg::DevicesUpdated {
                                        devices: vec![],
                                        active_serial: None,
                                        info: DeviceInfo::default(),
                                        error: Some("Developer Mode & ADB disabled. Restart phone once if you used Wireless ADB.".into()),
                                    });
                                    let _ = tx.send(BgMsg::Progress(1.0));
                                    let _ = tx.send(BgMsg::Status("Exited Developer Mode safely. Reboot once if Wireless ADB was used.".into()));
                                    let _ = tx.send(BgMsg::Busy(false));
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.perf_running.store(false, Ordering::Relaxed);
        self.watcher_stop.store(true, Ordering::Relaxed);
        let _ = self.cfg.save();
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(WINDOW_TITLE)
            .with_icon(Arc::new(theme::app_icon()))
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([720.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        WINDOW_TITLE,
        options,
        Box::new(|cc| Ok(Box::new(UapApp::new(cc)))),
    )
}
