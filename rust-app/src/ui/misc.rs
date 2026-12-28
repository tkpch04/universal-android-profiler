use crate::adb::{check_github_latest_release, download_and_stage_update, AdbClient};
use crate::app::{BgMsg, UapApp};
use crate::config::{AppConfig, APP_AUTHOR, APP_NAME, APP_SHORT, APP_VERSION, GITHUB_REPO, GITHUB_URL};
use crate::theme::{DANGER, SUCCESS, WARNING};
use eframe::egui::{self, CornerRadius, RichText, Stroke, Vec2};
use std::sync::atomic::Ordering;

impl UapApp {
    pub(crate) fn ui_settings(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let p = self.pal();
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.label(RichText::new("Settings").color(p.text_primary).size(21.0).strong());
            ui.add_space(10.0);
            Self::hairline(p, ui);
            ui.add_space(12.0);

            Self::section_label(p, ui, "APPEARANCE & TYPOGRAPHY");
            ui.horizontal(|ui| {
                ui.label(RichText::new("Color Mode").color(p.text_primary).size(12.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for (lbl, is_dark) in [("Light", false), ("Dark", true)] {
                        let sel = self.cfg.dark_mode == is_dark;
                        if ui.add(self.segmented_btn(p, lbl, sel)).clicked() {
                            self.cfg.dark_mode = is_dark;
                            Self::apply_style(ctx, &self.cfg);
                            let _ = self.cfg.save();
                        }
                    }
                });
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("UI & Font Scale").color(p.text_primary).size(12.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for (lbl, val) in [("XL (120%)", 1.20_f32), ("Large (110%)", 1.10), ("Native (100%)", 1.00), ("Compact (90%)", 0.90)] {
                        let sel = (self.cfg.ui_scale - val).abs() < 0.03;
                        if ui.add(self.segmented_btn(p, lbl, sel)).clicked() {
                            self.cfg.ui_scale = val;
                            Self::apply_style(ctx, &self.cfg);
                            let _ = self.cfg.save();
                        }
                    }
                });
            });

            ui.add_space(16.0);
            Self::hairline(p, ui);
            ui.add_space(12.0);

            Self::section_label(p, ui, "LIVE TELEMETRY & SENSORS");
            ui.horizontal(|ui| {
                ui.label(RichText::new("Sampling Interval").color(p.text_primary).size(12.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for (lbl, ms) in [("5s", 5000u64), ("2s", 2000), ("1s", 1000), ("500ms (2Hz)", 500), ("250ms (4Hz)", 250)] {
                        let sel = self.cfg.poll_interval_ms == ms;
                        if ui.add(self.segmented_btn(p, lbl, sel)).clicked() {
                            self.cfg.poll_interval_ms = ms;
                            self.poll_interval_atomic.store(ms, Ordering::Relaxed);
                            let _ = self.cfg.save();
                        }
                    }
                });
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new("Applies live without restarting monitor. 500ms-1s recommended for accurate FPS/Watt; 250ms adds slight ADB CPU load.")
                    .color(p.text_muted)
                    .size(11.0),
            );
            ui.add_space(10.0);
            if ui.checkbox(&mut self.cfg.auto_refresh_on_start, RichText::new("Auto-detect ADB device on startup").color(p.text_primary).size(12.5)).changed() {
                let _ = self.cfg.save();
            }
            ui.add_space(6.0);
            if ui.checkbox(&mut self.cfg.auto_save_on_stop, RichText::new("Auto-save HTML + CSV report automatically when stopping monitor").color(p.text_primary).size(12.5)).changed() {
                let _ = self.cfg.save();
            }

            ui.add_space(16.0);
            Self::hairline(p, ui);
            ui.add_space(12.0);

            Self::section_label(p, ui, "STORAGE & OUTPUT FOLDER");
            ui.label(
                RichText::new("Screenshots, HTML+CSV reports, and snapshots save automatically into this folder (no Save dialog popups).")
                    .color(p.text_muted)
                    .size(11.0),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(egui::TextEdit::singleline(&mut self.cfg.export_dir).desired_width(360.0).hint_text("Documents\\UAP"))
                    .lost_focus()
                {
                    let _ = self.cfg.save();
                }
                if ui.add(Self::subtle_button(p, "Browse Folder...")).clicked() {
                    if let Some(dir) = rfd::FileDialog::new()
                        .set_directory(self.cfg.output_root())
                        .pick_folder()
                    {
                        self.cfg.export_dir = dir.display().to_string();
                        let _ = self.cfg.save();
                        self.status_text = format!("Output folder set to {}", self.cfg.export_dir);
                    }
                }
                if ui.add(Self::subtle_button(p, "Open Folder")).clicked() {
                    Self::open_folder(&self.cfg.output_root());
                }
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new("Subfolders created automatically: reports\\  ·  screenshots\\  ·  snapshots\\")
                    .monospace()
                    .color(p.text_muted)
                    .size(10.5),
            );

            ui.add_space(16.0);
            Self::hairline(p, ui);
            ui.add_space(12.0);

            Self::section_label(p, ui, "ADB ENGINE");
            ui.label(
                RichText::new(format!(
                    "Active Binary: {}",
                    self.adb.adb_path.as_ref().map(|x| x.display().to_string()).unwrap_or_else(|| "Not Found".into())
                ))
                .monospace()
                .color(p.text_secondary)
                .size(11.0),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.cfg.custom_adb_path).desired_width(300.0).hint_text("Leave blank for auto-detect"));
                if ui.add(Self::subtle_button(p, "Browse adb.exe")).clicked() {
                    if let Some(path) = rfd::FileDialog::new().add_filter("ADB", &["exe"]).pick_file() {
                        self.cfg.custom_adb_path = path.display().to_string();
                        self.adb = AdbClient::new(Some(&self.cfg.custom_adb_path));
                        let _ = self.cfg.save();
                        self.refresh_devices();
                    }
                }
                if ui.add(Self::subtle_button(p, "Restart ADB Server")).clicked() {
                    let adb = self.adb.clone();
                    let tx = self.tx.clone();
                    std::thread::spawn(move || {
                        let _ = adb.run(&["kill-server"], false);
                        let res = adb.run(&["start-server"], false);
                        let _ = tx.send(BgMsg::Log(format!("[ADB] Restart server: {}", res.combined())));
                        let _ = tx.send(BgMsg::Status("ADB server restarted.".into()));
                    });
                }
            });

            ui.add_space(16.0);
            Self::hairline(p, ui);
            ui.add_space(12.0);

            ui.horizontal(|ui| {
                if ui.add(Self::subtle_button(p, "Reset Settings to Default")).clicked() {
                    self.cfg = AppConfig::default();
                    self.cfg.show_welcome = false;
                    self.poll_interval_atomic.store(self.cfg.poll_interval_ms, Ordering::Relaxed);
                    Self::apply_style(ctx, &self.cfg);
                    let _ = self.cfg.save();
                    self.status_text = "Settings reset to defaults.".into();
                }
                ui.label(RichText::new(format!("Config: {}", AppConfig::config_path().display())).monospace().color(p.text_muted).size(10.5));
            });
        });
    }

    pub(crate) fn ui_log(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Activity Log").color(p.text_primary).size(21.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(Self::subtle_button(p, "Clear")).clicked() {
                    self.logs.clear();
                }
                if ui.add(Self::subtle_button(p, "Copy All")).clicked() {
                    ui.ctx().copy_text(self.logs.join("\n"));
                    self.status_text = "Log copied to clipboard.".into();
                }
            });
        });
        ui.add_space(10.0);
        Self::hairline(p, ui);
        ui.add_space(8.0);

        egui::Frame::NONE
            .fill(p.plot_bg)
            .corner_radius(CornerRadius::same(6))
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.style_mut().interaction.selectable_labels = true;
                ui.set_min_size(ui.available_size());
                egui::ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
                    for line in &self.logs {
                        let col = if line.contains("FAILED") || line.contains("[ERROR]") || line.contains("[FAIL]") {
                            DANGER
                        } else if line.contains("[WARN]") {
                            WARNING
                        } else if line.contains("[OK]") || line.contains("-> OK") {
                            SUCCESS
                        } else {
                            p.text_primary
                        };
                        ui.label(RichText::new(line).monospace().color(col).size(11.5));
                    }
                });
            });
    }

    pub(crate) fn ui_about(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let p = self.pal();
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(APP_NAME).color(p.text_primary).size(24.0).strong());
                ui.label(RichText::new(format!("{} v{}", APP_SHORT, APP_VERSION)).monospace().color(self.accent()).strong().size(13.0));
            });
            ui.label(
                RichText::new("Zero-Root Android Hardware Profiler, Per-Frame FPS Telemetry & HyperOS Optimizer")
                    .color(p.text_secondary)
                    .size(13.0),
            );
            ui.add_space(4.0);
            ui.label(RichText::new(format!("Created by {}", APP_AUTHOR)).color(p.text_primary).strong().size(12.5));

            ui.add_space(14.0);
            Self::hairline(p, ui);
            ui.add_space(14.0);

            // Updates & Links
            Self::section_label(p, ui, "UPDATES & LINKS");
            let avail_rel = self.update_available.clone();
            ui.horizontal_wrapped(|ui| {
                let chk_lbl = if self.update_checking { "Checking GitHub..." } else { "Check for Updates" };
                let chk_enabled = !self.update_checking && !self.update_installing;
                let chk_btn = if avail_rel.is_some() {
                    Self::subtle_button(p, chk_lbl)
                } else {
                    self.accent_button(chk_lbl)
                };
                if ui.add_enabled(chk_enabled, chk_btn).clicked() {
                    self.update_checking = true;
                    self.update_status = None;
                    let tx = self.tx.clone();
                    std::thread::spawn(move || {
                        let res = check_github_latest_release(GITHUB_REPO);
                        let _ = tx.send(BgMsg::UpdateCheckResult(res));
                    });
                }

                if let Some(rel) = avail_rel {
                    if let Some(zip_url) = rel.zip_url {
                        let inst_lbl = if self.update_installing {
                            format!("Downloading {}...", rel.tag)
                        } else {
                            format!("Download & Install {}", rel.tag)
                        };
                        if ui.add_enabled(!self.update_installing, self.accent_button(&inst_lbl)).clicked() {
                            self.update_installing = true;
                            self.status_text = format!("Downloading UAP {} from GitHub...", rel.tag);
                            self.progress = 0.35;
                            self.update_status = Some((true, format!("Downloading {} and preparing auto-update...", rel.tag)));
                            let tx = self.tx.clone();
                            let tag = rel.tag.clone();
                            std::thread::spawn(move || {
                                let _ = tx.send(BgMsg::Log(format!("[Update] Downloading {}...", zip_url)));
                                let res = download_and_stage_update(GITHUB_REPO, &tag, &zip_url);
                                let _ = tx.send(BgMsg::Progress(if res.is_ok() { 1.0 } else { 0.0 }));
                                let _ = tx.send(BgMsg::UpdateStageResult(res));
                            });
                        }
                    } else if ui.add(self.accent_button(&format!("Open Release {}", rel.tag))).clicked() {
                        ctx.open_url(egui::OpenUrl::new_tab(rel.html_url));
                    }
                }

                if ui.add(Self::subtle_button(p, "GitHub Repository")).clicked() {
                    ctx.open_url(egui::OpenUrl::new_tab(GITHUB_URL));
                }
                if ui.add(Self::subtle_button(p, "Report an Issue")).clicked() {
                    ctx.open_url(egui::OpenUrl::new_tab(format!("{}/issues", GITHUB_URL)));
                }
                if ui.add(Self::subtle_button(p, "Open Setup Guide & Terms")).clicked() {
                    self.welcome_open = true;
                }
            });
            if let Some((ok, ref msg)) = self.update_status {
                ui.add_space(8.0);
                ui.label(RichText::new(msg).color(if ok { SUCCESS } else { WARNING }).size(12.0));
            }

            ui.add_space(16.0);
            Self::hairline(p, ui);
            ui.add_space(14.0);

            // Specs & Info (crisp, zero marketing fluff)
            Self::section_label(p, ui, "INFO");
            egui::Grid::new("about_specs").num_columns(2).spacing([24.0, 7.0]).show(ui, |ui| {
                for (k, v) in [
                    ("Author", APP_AUTHOR),
                    ("Engine", "Native Rust + egui (OpenGL, zero WebView)"),
                    ("Devices", "Universal Android (Snapdragon, MediaTek, Exynos, Tensor) + HyperOS Module"),
                    ("Telemetry", "SurfaceFlinger per-frame latency, ThermalHAL/sysfs provenance, battery fuel gauge"),
                    ("Protected", "Joyose, PowerKeeper, FindDevice, XMSF, PackageInstaller"),
                    ("License", "MIT Open-Source"),
                ] {
                    ui.label(RichText::new(k).color(p.text_muted).size(12.0));
                    ui.label(RichText::new(v).color(p.text_primary).size(12.0));
                    ui.end_row();
                }
            });
        });
    }

    pub(crate) fn ui_welcome_modal(&mut self, ctx: &egui::Context) {
        if !self.welcome_open {
            return;
        }
        let p = self.pal();
        // Dim & lock background window so focus stays strictly on setup guide and output folder selection
        self.draw_modal_scrim(ctx, "welcome_backdrop_scrim");
        egui::Window::new(format!("Welcome to {} ({}) v{}", APP_NAME, APP_SHORT, APP_VERSION))
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .max_width(570.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(p.bg_card)
                    .stroke(Stroke::new(1.5_f32, p.border_strong))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::same(18)),
            )
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Zero-Root Android Hardware Profiler, Per-Frame Telemetry & HyperOS Optimizer")
                        .color(p.text_secondary)
                        .size(12.0),
                );
                ui.add_space(10.0);
                Self::hairline(p, ui);
                ui.add_space(10.0);

                ui.label(RichText::new("1. CHOOSE OUTPUT FOLDER (AUTO-SAVE REPORTS & SCREENSHOTS)").color(self.accent()).strong().size(10.5));
                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.cfg.export_dir)
                            .desired_width(390.0)
                            .hint_text("Documents\\UAP"),
                    );
                    if ui.add(Self::subtle_button(p, "Browse...")).clicked() {
                        if let Some(dir) = rfd::FileDialog::new()
                            .set_directory(self.cfg.output_root())
                            .pick_folder()
                        {
                            self.cfg.export_dir = dir.display().to_string();
                            let _ = self.cfg.save();
                        }
                    }
                });
                ui.label(
                    RichText::new("All screenshots, HTML+CSV benchmark reports, and snapshots save here in 1 click (reports\\, screenshots\\, snapshots\\).")
                        .color(p.text_muted)
                        .size(10.5),
                );
                ui.add_space(4.0);
                ui.checkbox(
                    &mut self.cfg.auto_save_on_stop,
                    RichText::new("Auto-save HTML + CSV report when clicking Stop Monitor").color(p.text_secondary).size(11.5),
                );

                ui.add_space(8.0);
                Self::hairline(p, ui);
                ui.add_space(8.0);

                ui.label(RichText::new("2. QUICK SETUP (REQUIRED BEFORE FIRST USE)").color(self.accent()).strong().size(10.5));
                ui.add_space(5.0);
                for (step, desc) in [
                    ("Enable Developer Options", "Settings > About phone > tap 'Build number' (or 'OS version' on HyperOS) 7 times."),
                    ("Enable USB Debugging", "Developer options > enable 'USB debugging' (on HyperOS, also enable 'USB debugging (Security settings)')."),
                    ("Connect & Authorize", "Plug in via USB and tap 'Allow' on your phone. For unplugged battery wattage monitoring, use Toolbox > Auto-Connect Wi-Fi (1-Click)."),
                ] {
                    ui.label(RichText::new(step).color(p.text_primary).strong().size(12.0));
                    ui.label(RichText::new(desc).color(p.text_secondary).size(11.0));
                    ui.add_space(4.0);
                }

                ui.add_space(6.0);
                Self::hairline(p, ui);
                ui.add_space(8.0);

                ui.label(RichText::new("3. SAFETY, SENSITIVE APPS & TERMS OF USE").color(WARNING).strong().size(10.5));
                ui.add_space(4.0);
                ui.label(
                    RichText::new("• Non-root ADB only - your bootloader stays locked and system partitions remain untouched.\n• Core bootloop-risk packages (Joyose, PowerKeeper, FindDevice, XMSF, PackageInstaller) are hard-protected.\n• Tweaks marked EXPERIMENTAL alter system power/thermal behavior; use with a cooler and at your own discretion.\n• Banking, e-wallet, government, and anti-cheat apps may block access while Developer Options, USB Debugging, or Wireless ADB are ON. When finished, click 'Exit Dev Mode (Safe)' (and reboot once if you used Wireless ADB) to restore normal non-developer status.\n• All tweaks can be undone via 'Revert All to Stock' or 'Restore Selected'.")
                        .color(p.text_secondary)
                        .size(11.0),
                );

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.checkbox(
                        &mut self.welcome_dont_show,
                        RichText::new("Don't show this again").color(p.text_primary).size(12.0),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(self.accent_button("I Understand - Get Started")).clicked() {
                            let _ = self.cfg.output_root();
                            self.welcome_open = false;
                            self.cfg.show_welcome = !self.welcome_dont_show;
                            let _ = self.cfg.save();
                        }
                    });
                });
            });
    }
}
