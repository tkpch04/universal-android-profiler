use crate::adb::DeviceEntry;
use crate::app::{ConfirmAction, UapApp};
use crate::theme::{sanitize_setting, DANGER, POCO_YELLOW, SUCCESS};
use crate::tweaks::{export_snapshot, PRESETS};
use eframe::egui::{self, RichText};

impl UapApp {
    pub(crate) fn ui_dashboard(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        let wide = ui.available_width() >= 760.0;
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Dashboard").color(p.text_primary).size(21.0).strong());
                ui.add_space(10.0);

                // Connection mode filter (All / USB / Wi-Fi)
                for mode in ["All", "USB", "Wi-Fi"] {
                    let act = self.conn_filter == mode;
                    if ui.add(self.segmented_btn(p, mode, act)).clicked() {
                        self.conn_filter = mode.to_string();
                        let pick = self.devices.iter().find(|d| {
                            d.state == "device"
                                && (mode == "All"
                                    || (mode == "USB" && !d.is_wireless())
                                    || (mode == "Wi-Fi" && d.is_wireless()))
                        });
                        if let Some(d) = pick {
                            if Some(&d.serial) != self.adb.serial.as_ref() {
                                self.adb.serial = Some(d.serial.clone());
                                self.refresh_devices();
                            }
                        }
                    }
                }

                let cur_label = self
                    .devices
                    .iter()
                    .find(|d| Some(&d.serial) == self.adb.serial.as_ref())
                    .map(|d| d.display_name())
                    .unwrap_or_else(|| "No device detected".into());
                egui::ComboBox::from_id_salt("dev_combo")
                    .width(if wide { 275.0 } else { 210.0 })
                    .selected_text(RichText::new(cur_label).color(p.text_primary).size(12.0))
                    .show_ui(ui, |ui| {
                        let devs: Vec<DeviceEntry> = self
                            .devices
                            .iter()
                            .filter(|d| {
                                self.conn_filter == "All"
                                    || (self.conn_filter == "USB" && !d.is_wireless())
                                    || (self.conn_filter == "Wi-Fi" && d.is_wireless())
                            })
                            .cloned()
                            .collect();
                        if devs.is_empty() {
                            ui.label(RichText::new(format!("No {} devices found", self.conn_filter)).color(p.text_muted).size(11.5));
                        }
                        for d in devs {
                            if ui.selectable_label(Some(&d.serial) == self.adb.serial.as_ref(), d.display_name()).clicked()
                                && d.state == "device"
                            {
                                self.adb.serial = Some(d.serial);
                                self.refresh_devices();
                            }
                        }
                        ui.separator();
                        if ui.selectable_label(false, "+ Auto-Connect Wi-Fi (from USB)").clicked() {
                            self.auto_connect_wireless();
                        }
                    });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_enabled(!self.busy, self.accent_button("Refresh")).clicked() {
                        self.refresh_devices();
                    }
                    let active_dev = self.devices.iter().find(|d| Some(&d.serial) == self.adb.serial.as_ref());
                    let (badge, col) = match active_dev {
                        Some(d) => (format!("● Connected ({})", d.transport_tag()), SUCCESS),
                        None if self.adb.serial.is_some() => ("● Connected".into(), SUCCESS),
                        None => ("● Disconnected".into(), DANGER),
                    };
                    ui.label(RichText::new(badge).color(col).strong().size(12.0));
                });
            });

            ui.add_space(12.0);
            Self::hairline(p, ui);
            ui.add_space(12.0);

            // Hardware Summary Strip
            let lvl = self.device_info.battery_level.map(|v| format!("{}%", v)).unwrap_or_else(|| "--%".into());
            let tmp = self.device_info.battery_temp_c.map(|v| format!("{}°C", v)).unwrap_or_else(|| "--°C".into());
            let dev_sub = if let Some(ref e) = self.conn_error {
                e.clone()
            } else {
                format!("{}  ·  {}", self.device_info.hyperos_version, self.device_info.codename)
            };
            ui.columns(3, |cols| {
                cols[0].horizontal(|ui| {
                    ui.label(RichText::new("DEVICE & OS").color(p.text_muted).size(10.0).strong());
                    if self.adb.serial.is_some() {
                        let oem_lbl = if self.device_info.is_hyperos { "HYPEROS" } else { "ANDROID" };
                        let oem_col = if self.device_info.is_hyperos { POCO_YELLOW } else { p.text_muted };
                        ui.label(RichText::new(oem_lbl).monospace().color(oem_col).strong().size(9.5));
                    }
                });
                cols[0].add_space(3.0);
                cols[0].label(RichText::new(&self.device_info.model).color(p.text_primary).size(16.5).strong());
                cols[0].label(RichText::new(dev_sub).color(p.text_secondary).size(11.0));

                cols[1].label(RichText::new("BATTERY & THERMALS").color(p.text_muted).size(10.0).strong());
                cols[1].add_space(3.0);
                cols[1].label(
                    RichText::new(format!("{} · {}", lvl, self.device_info.battery_status))
                        .color(p.text_primary)
                        .size(16.5)
                        .strong(),
                );
                cols[1].label(
                    RichText::new(format!("Temp {} · Health: {}", tmp, self.device_info.battery_health))
                        .color(p.text_secondary)
                        .size(11.0),
                );

                cols[2].label(RichText::new("STORAGE & PLATFORM").color(p.text_muted).size(10.0).strong());
                cols[2].add_space(3.0);
                cols[2].label(RichText::new(&self.device_info.storage_summary).color(p.text_primary).size(16.5).strong());
                let hz_tag = if self.device_info.max_refresh_hz > 0 {
                    format!(" · {}Hz", self.device_info.max_refresh_hz)
                } else {
                    String::new()
                };
                cols[2].label(
                    RichText::new(format!("{} · Android {}{}", self.device_info.soc, self.device_info.android_version, hz_tag))
                        .color(p.text_secondary)
                        .size(11.0),
                );
            });

            ui.add_space(16.0);
            Self::hairline(p, ui);
            ui.add_space(12.0);

            // Live Settings Readback (sanitized - zero raw "null" strings)
            Self::section_label(p, ui, "LIVE DEVICE SETTINGS");
            let s = &self.device_info.settings;
            let raw = |k: &str| s.get(k).map(|v| v.as_str()).unwrap_or("");
            let fmt_triple = |a: &str, b: &str, c: &str| -> (String, bool) {
                let (sa, ma) = sanitize_setting(a, "Default");
                let (sb, mb) = sanitize_setting(b, "Default");
                let (sc, mc) = sanitize_setting(c, "Default");
                (format!("{} / {} / {}", sa, sb, sc), ma && mb && mc)
            };
            let rr_val = fmt_triple(raw("min_refresh_rate"), raw("peak_refresh_rate"), raw("user_refresh_rate"));
            let anim_val = fmt_triple(raw("window_animation_scale"), raw("transition_animation_scale"), raw("animator_duration_scale"));
            let blur_val = match raw("disable_window_blurs").trim() {
                "1" => ("Disabled".to_string(), false),
                "0" => ("Enabled".to_string(), false),
                other => sanitize_setting(other, "Default"),
            };
            let freezer_val = sanitize_setting(raw("cached_apps_freezer"), "Default");
            let ram_ext_val = match raw("ram_expand_size").trim() {
                "0" => ("Disabled (0 GB)".to_string(), false),
                other => {
                    let (v, muted) = sanitize_setting(other, "Default");
                    if !muted && v.chars().all(|c| c.is_ascii_digit()) {
                        (format!("{} GB", v), false)
                    } else {
                        (v, muted)
                    }
                }
            };
            let msa_val = sanitize_setting(raw("msa_status"), "—");

            ui.columns(2, |cols| {
                let pairs = [
                    ("dash_cfg_l", [("Refresh Rate (min/peak/user)", rr_val), ("Animation Scales", anim_val), ("Window Blurs", blur_val)]),
                    ("dash_cfg_r", [("Cached Apps Freezer", freezer_val), ("Virtual RAM Extension", ram_ext_val), ("System Ads (MSA)", msa_val)]),
                ];
                for (i, (id, rows)) in pairs.into_iter().enumerate() {
                    egui::Grid::new(id).num_columns(2).spacing([20.0, 6.0]).show(&mut cols[i], |ui| {
                        for (k, (v, muted)) in rows {
                            ui.label(RichText::new(k).color(p.text_secondary).size(11.5));
                            ui.label(RichText::new(v).monospace().color(if muted { p.text_muted } else { p.text_primary }).strong().size(11.5));
                            ui.end_row();
                        }
                    });
                }
            });

            ui.add_space(16.0);
            Self::hairline(p, ui);
            ui.add_space(12.0);

            // Target Refresh Rate Picker + Profiles
            ui.horizontal(|ui| {
                ui.label(RichText::new("PROFILES").color(p.text_muted).size(10.5).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for (lbl, hz) in [("144Hz", 144u32), ("120Hz", 120), ("90Hz", 90), ("60Hz", 60), ("Auto", 0)] {
                        let sel = self.cfg.target_refresh_hz == hz;
                        let text = if hz == 0 {
                            if self.device_info.max_refresh_hz > 0 {
                                format!("Auto ({}Hz)", self.device_info.max_refresh_hz)
                            } else {
                                "Auto".to_string()
                            }
                        } else {
                            lbl.to_string()
                        };
                        if ui.add(self.segmented_btn(p, &text, sel)).clicked() {
                            self.cfg.target_refresh_hz = hz;
                            let _ = self.cfg.save();
                        }
                    }
                    ui.label(RichText::new("Target Hz:").color(p.text_muted).size(11.0));
                });
            });
            ui.add_space(10.0);

            let cols_n = if wide { 4 } else { 2 };
            for chunk in PRESETS.chunks(cols_n) {
                ui.columns(chunk.len(), |cols| {
                    for (idx, preset) in chunk.iter().enumerate() {
                        let ui = &mut cols[idx];
                        let is_active = self.active_preset.as_deref() == Some(preset.name);
                        Self::card_frame(p, 12, is_active.then(|| POCO_YELLOW.linear_multiply(0.8))).show(ui, |ui| {
                                ui.set_min_width((ui.available_width() - 4.0).max(120.0));
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(preset.name).color(p.text_primary).strong().size(13.0));
                                    if is_active {
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            ui.label(RichText::new("ACTIVE").monospace().color(POCO_YELLOW).strong().size(9.5));
                                        });
                                    }
                                });
                                ui.add_space(4.0);
                                ui.label(RichText::new(preset.description).color(p.text_secondary).size(11.0));
                                ui.add_space(10.0);
                                let btn_lbl = if is_active {
                                    format!("Re-Apply {}", preset.name)
                                } else {
                                    format!("Apply {}", preset.name)
                                };
                                if ui
                                    .add_enabled(
                                        !self.busy && self.adb.serial.is_some(),
                                        Self::outline_button(p, &btn_lbl, is_active),
                                    )
                                    .clicked()
                                {
                                    self.confirm_modal = Some((
                                        format!("Apply {}", preset.name),
                                        format!("Apply '{}' profile ({}Hz) to {}?", preset.name, self.effective_target_hz(), self.device_info.model),
                                        ConfirmAction::ApplyPreset(preset.name.to_string()),
                                    ));
                                }
                            });
                    }
                });
                ui.add_space(10.0);
            }

            ui.add_space(8.0);
            Self::hairline(p, ui);
            ui.add_space(12.0);

            ui.horizontal(|ui| {
                if ui.add(Self::subtle_button(p, "Export Diagnostic Snapshot (.json)")).clicked() {
                    let fname = format!("uap_snapshot_{}.json", chrono::Local::now().format("%Y%m%d_%H%M%S"));
                    let path = self.cfg.snapshots_dir().join(&fname);
                    match export_snapshot(&self.device_info, &self.package_states, &path) {
                        Ok(_) => {
                            self.push_log(format!("[OK] Saved snapshot: {}", path.display()));
                            self.status_text = format!("Snapshot saved: {}", fname);
                        }
                        Err(e) => self.push_log(format!("[ERROR] Export failed: {}", e)),
                    }
                }
                if ui.add(Self::subtle_button(p, "Open Output Folder")).clicked() {
                    Self::open_folder(&self.cfg.output_root());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_enabled(!self.busy && self.adb.serial.is_some(), Self::danger_outline_button("Revert All to Stock")).clicked() {
                        self.confirm_modal = Some((
                            "Revert All Tweaks".into(),
                            "Reset refresh rate, animations, blurs, Virtual RAM, freezer, perf mode, and telemetry back to stock defaults?".into(),
                            ConfirmAction::RevertAll,
                        ));
                    }
                    ui.add_space(6.0);
                    if ui.add_enabled(!self.busy && self.adb.serial.is_some(), Self::subtle_button(p, "Exit Dev Mode (Safe)")).clicked() {
                        self.confirm_modal = Some((
                            "Exit Developer Mode".into(),
                            "Turn off Wireless Debugging, USB Debugging, and Developer Options on your phone so sensitive apps (banking, e-wallet, government, anti-cheat) work normally again?\n\nNote: This disconnects UAP. If you used Wireless ADB (TCP/IP 5555), restart your phone once to fully close the port.".into(),
                            ConfirmAction::ExitDevMode,
                        ));
                    }
                });
            });
        });
    }

}
