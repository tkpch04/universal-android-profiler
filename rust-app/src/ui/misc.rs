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

            Self::section_label(p, ui, "STARTUP & ONBOARDING");
            ui.horizontal(|ui| {
                if ui
                    .checkbox(
                        &mut self.cfg.show_welcome,
                        RichText::new("Show Setup Guide & live ADB checklist on launch").color(p.text_primary).size(12.0),
                    )
                    .changed()
                {
                    self.welcome_dont_show = !self.cfg.show_welcome;
                    let _ = self.cfg.save();
                }
                ui.add_space(10.0);
                if ui.add(Self::subtle_button(p, "Open Setup Guide Now")).clicked() {
                    self.welcome_open = true;
                    self.welcome_dont_show = !self.cfg.show_welcome;
                    self.welcome_active.store(true, Ordering::Relaxed);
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
                    self.welcome_dont_show = !self.cfg.show_welcome;
                    self.welcome_active.store(true, Ordering::Relaxed);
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

    fn draw_check_circle(ui: &mut egui::Ui, size: f32) {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
        let painter = ui.painter();
        let c = rect.center();
        let r = size * 0.46;
        painter.circle_filled(c, r, SUCCESS.linear_multiply(0.2));
        painter.circle_stroke(c, r, Stroke::new(1.5_f32, SUCCESS));
        let p1 = egui::pos2(c.x - r * 0.42, c.y + r * 0.02);
        let p2 = egui::pos2(c.x - r * 0.08, c.y + r * 0.36);
        let p3 = egui::pos2(c.x + r * 0.46, c.y - r * 0.30);
        painter.line_segment([p1, p2], Stroke::new(2.0_f32, SUCCESS));
        painter.line_segment([p2, p3], Stroke::new(2.0_f32, SUCCESS));
    }

    pub(crate) fn ui_welcome_modal(&mut self, ctx: &egui::Context) {
        if !self.welcome_open {
            return;
        }
        let p = self.pal();
        self.welcome_active.store(true, Ordering::Relaxed);
        let adb_ok = self.adb.serial.is_some();
        let unauth = !adb_ok && self.devices.iter().any(|d| d.state == "unauthorized");
        let sec_ok = adb_ok && (self.adb_security_ok || !self.device_info.is_hyperos);
        let wifi_ok = adb_ok && (self.adb_wireless_ok || self.devices.iter().any(|d| d.state == "device" && d.is_wireless()));

        self.draw_modal_scrim(ctx, "welcome_backdrop_scrim");
        egui::Window::new(format!("Welcome to {} ({}) v{}", APP_NAME, APP_SHORT, APP_VERSION))
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .max_width(580.0)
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

                egui::ScrollArea::vertical().max_height(470.0).show(ui, |ui| {
                    ui.label(RichText::new("1. LIVE DEVICE SETUP CHECKLIST").color(self.accent()).strong().size(10.5));
                    ui.add_space(6.0);

                    let adb_sub = if adb_ok {
                        let dev_tag = self
                            .devices
                            .iter()
                            .find(|d| Some(&d.serial) == self.adb.serial.as_ref())
                            .map(|d| d.transport_tag())
                            .unwrap_or("USB");
                        (format!("Connected: {} ({})", self.device_info.model, dev_tag), SUCCESS)
                    } else if unauth {
                        ("Tap 'Allow USB debugging' on your phone screen now.".into(), WARNING)
                    } else {
                        ("Enable Developer Options > 'USB debugging', then plug in your phone via USB.".into(), p.text_secondary)
                    };

                    let sec_sub = if !adb_ok {
                        ("Waiting for ADB connection first...".into(), p.text_muted)
                    } else if !self.device_info.is_hyperos {
                        ("Not required on non-HyperOS Android.".into(), SUCCESS)
                    } else if sec_ok {
                        ("Enabled - ADB settings write access ready.".into(), SUCCESS)
                    } else {
                        ("Developer options > enable 'USB debugging (Security settings)' (needed for Tweaks).".into(), WARNING)
                    };

                    let wifi_sub = if wifi_ok {
                        ("Active - ready for unplugged battery wattage monitoring.".into(), SUCCESS)
                    } else if adb_ok {
                        ("Optional: enable 'Wireless debugging' or use Toolbox > Auto-Connect Wi-Fi.".into(), p.text_secondary)
                    } else {
                        ("Optional: enable 'Wireless debugging' for unplugged battery wattage.".into(), p.text_muted)
                    };

                    let rows = [
                        ("USB Debugging (ADB Connection)", "Required", adb_sub, adb_ok, false),
                        ("USB Debugging (Security settings)", "HyperOS", sec_sub, sec_ok, false),
                        ("Wireless Debugging", "Optional", wifi_sub, wifi_ok, true),
                    ];
                    for (title, tag, (sub, sub_col), done, optional) in rows {
                        egui::Frame::NONE
                            .fill(p.bg_main)
                            .stroke(Stroke::new(1.0_f32, if done { SUCCESS.linear_multiply(0.55) } else { p.border }))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(egui::Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(title).color(p.text_primary).strong().size(12.0));
                                            ui.label(
                                                RichText::new(format!("[{}]", tag))
                                                    .monospace()
                                                    .color(if optional { p.text_muted } else { self.accent() })
                                                    .size(10.0),
                                            );
                                        });
                                        ui.label(RichText::new(sub).color(sub_col).size(11.0));
                                    });
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if done {
                                            Self::draw_check_circle(ui, 18.0);
                                        } else {
                                            let sp_col = if optional { p.text_muted } else { self.accent() };
                                            ui.add(egui::Spinner::new().size(15.0).color(sp_col));
                                        }
                                        if optional && !done && self.adb.adb_path.is_some() {
                                            ui.add_space(6.0);
                                            if ui.add(Self::subtle_button(p, "Pair via QR")).clicked() {
                                                self.start_qr_pairing();
                                            }
                                        }
                                    });
                                });
                            });
                        ui.add_space(5.0);
                    }

                    ui.add_space(6.0);
                    Self::hairline(p, ui);
                    ui.add_space(8.0);

                    ui.label(RichText::new("2. OUTPUT FOLDER (AUTO-SAVE REPORTS & SCREENSHOTS)").color(self.accent()).strong().size(10.5));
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
                    ui.add_space(4.0);
                    ui.checkbox(
                        &mut self.cfg.auto_save_on_stop,
                        RichText::new("Auto-save HTML + CSV report when clicking Stop Monitor").color(p.text_secondary).size(11.5),
                    );

                    ui.add_space(8.0);
                    Self::hairline(p, ui);
                    ui.add_space(8.0);

                    ui.label(RichText::new("3. SAFETY, SENSITIVE APPS & TERMS OF USE").color(WARNING).strong().size(10.5));
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("• Non-root ADB only - bootloader stays locked and system partitions remain untouched.\n• Core bootloop-risk packages (Joyose, PowerKeeper, FindDevice, XMSF, PackageInstaller) are hard-protected.\n• Banking, e-wallet, government, and anti-cheat apps may block access while Developer Options, USB Debugging, or Wireless ADB are ON. Click 'Exit Dev Mode (Safe)' when finished.\n• All tweaks can be undone via 'Revert All to Stock' or 'Restore Selected'.")
                            .color(p.text_secondary)
                            .size(11.0),
                    );
                });

                ui.add_space(12.0);
                Self::hairline(p, ui);
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.checkbox(
                        &mut self.welcome_dont_show,
                        RichText::new("Don't show this again").color(p.text_primary).size(12.0),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let cta_lbl = if adb_ok { "I Understand - Get Started" } else { "Waiting for ADB..." };
                        if ui.add_enabled(adb_ok, self.accent_button(cta_lbl)).clicked() {
                            let _ = self.cfg.output_root();
                            self.welcome_open = false;
                            self.welcome_active.store(false, Ordering::Relaxed);
                            self.cfg.show_welcome = !self.welcome_dont_show;
                            let _ = self.cfg.save();
                        }
                        if !adb_ok && ui.add(Self::subtle_button(p, "Skip for now")).clicked() {
                            let _ = self.cfg.output_root();
                            self.welcome_open = false;
                            self.welcome_active.store(false, Ordering::Relaxed);
                            self.cfg.show_welcome = !self.welcome_dont_show;
                            let _ = self.cfg.save();
                        }
                    });
                });
            });
    }

    pub(crate) fn ui_qr_modal(&mut self, ctx: &egui::Context) {
        let Some((matrix, width, status, done, err)) = self
            .qr_pair
            .as_ref()
            .map(|q| (q.qr_matrix.clone(), q.qr_width, q.status.clone(), q.done, q.error))
        else {
            return;
        };
        let p = self.pal();
        self.draw_modal_scrim(ctx, "qr_backdrop_scrim");
        let mut do_close = false;
        let mut do_regen = false;

        egui::Window::new("Wireless Debugging - Pair via QR Code")
            .order(egui::Order::Tooltip)
            .collapsible(false)
            .resizable(false)
            .max_width(390.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(p.bg_card)
                    .stroke(Stroke::new(1.5_f32, p.border_strong))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::same(18)),
            )
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("On your phone (same Wi-Fi network):")
                            .color(p.text_secondary)
                            .size(11.5),
                    );
                    ui.label(
                        RichText::new("Developer options > Wireless debugging > Pair device with QR code")
                            .color(p.text_primary)
                            .strong()
                            .size(11.5),
                    );
                    ui.add_space(12.0);

                    // Crisp high-contrast vector QR code with 4-module quiet zone
                    let quiet = 4usize;
                    let total_mods = width + quiet * 2;
                    let box_px = 228.0_f32;
                    let cell = box_px / total_mods as f32;
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(box_px), egui::Sense::hover());
                    let painter = ui.painter();
                    painter.rect_filled(rect, CornerRadius::same(8), egui::Color32::WHITE);
                    for y in 0..width {
                        for x in 0..width {
                            if matrix[y * width + x] {
                                let min = egui::pos2(
                                    rect.left() + (x + quiet) as f32 * cell,
                                    rect.top() + (y + quiet) as f32 * cell,
                                );
                                let max = egui::pos2(min.x + cell + 0.35, min.y + cell + 0.35);
                                painter.rect_filled(egui::Rect::from_min_max(min, max), 0.0, egui::Color32::BLACK);
                            }
                        }
                    }

                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        let st_col = if err {
                            DANGER
                        } else if done {
                            SUCCESS
                        } else {
                            p.text_primary
                        };
                        ui.label(RichText::new(&status).color(st_col).strong().size(11.5));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if done && !err {
                                Self::draw_check_circle(ui, 16.0);
                            } else if !done {
                                ui.add(egui::Spinner::new().size(14.0).color(self.accent()));
                            }
                        });
                    });
                });

                ui.add_space(12.0);
                Self::hairline(p, ui);
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.add(Self::subtle_button(p, "Regenerate QR")).clicked() {
                        do_regen = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let close_btn = if done && !err {
                            self.accent_button("Done")
                        } else {
                            Self::subtle_button(p, "Close")
                        };
                        if ui.add(close_btn).clicked() {
                            do_close = true;
                        }
                    });
                });
            });

        if do_regen {
            self.start_qr_pairing();
        } else if do_close {
            self.cancel_qr_pairing();
        }
    }
}
