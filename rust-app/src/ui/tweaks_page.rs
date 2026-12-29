use crate::app::{BgMsg, ConfirmAction, UapApp};
use crate::theme::{DANGER, POCO_YELLOW, WARNING};
use crate::tweaks::{build_tweak_commands, PRESETS, TWEAKS};
use eframe::egui::{self, RichText};

impl UapApp {
    pub(crate) fn ui_tweaks(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        let is_hyperos = self.adb.serial.is_none() || self.device_info.is_hyperos;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Tweaks & Gaming").color(p.text_primary).size(21.0).strong());
            if self.adb.serial.is_some() && !is_hyperos {
                ui.label(
                    RichText::new("Universal Android mode (HyperOS-only tweaks skipped)")
                        .color(p.text_muted)
                        .size(11.0),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for pr in PRESETS.iter().rev() {
                    if ui.add(Self::subtle_button(p, pr.name)).clicked() {
                        for t in TWEAKS {
                            let allowed = !t.hyperos_only || is_hyperos;
                            self.tweak_checked.insert(t.id.to_string(), allowed && pr.tweaks.contains(&t.id));
                        }
                        self.status_text = format!("Loaded preset '{}'", pr.name);
                    }
                }
            });
        });
        ui.add_space(10.0);
        Self::hairline(p, ui);

        let mut restore_single: Option<&'static crate::tweaks::Tweak> = None;
        egui::ScrollArea::vertical().max_height(ui.available_height() - 52.0).show(ui, |ui| {
            for cat in ["Display & UI", "Gaming & Performance", "Privacy & Telemetry", "Experimental & Advanced"] {
                let is_exp = cat == "Experimental & Advanced";
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(cat.to_uppercase())
                            .color(if is_exp { DANGER } else { self.accent() })
                            .strong()
                            .size(10.5),
                    );
                    if is_exp {
                        ui.label(RichText::new("REVERSIBLE").color(WARNING).size(10.0).strong());
                    }
                });
                ui.add_space(4.0);
                for t in TWEAKS.iter().filter(|x| x.category == cat) {
                    ui.add_space(4.0);
                    let eff_hz = self.effective_target_hz();
                    let label_text = if t.id == "refresh_lock" {
                        format!("{} ({}Hz)", t.name, eff_hz)
                    } else {
                        t.name.to_string()
                    };
                    let mut checked = *self.tweak_checked.get(t.id).unwrap_or(&t.default_enabled);
                    let enabled_for_oem = !t.hyperos_only || is_hyperos;
                    ui.horizontal_wrapped(|ui| {
                        ui.add_enabled_ui(enabled_for_oem, |ui| {
                            if ui.checkbox(&mut checked, RichText::new(label_text).color(p.text_primary).strong().size(13.0)).changed() {
                                self.tweak_checked.insert(t.id.to_string(), checked);
                                if checked && t.id == "exp_joyose_clear" {
                                    self.tweak_checked.insert("exp_joyose_disable".into(), false);
                                } else if checked && t.id == "exp_joyose_disable" {
                                    self.tweak_checked.insert("exp_joyose_clear".into(), false);
                                }
                            }
                        });
                        if t.id == "refresh_lock" {
                            ui.add_space(8.0);
                            for (lbl, hz) in [("Auto", 0u32), ("60Hz", 60), ("90Hz", 90), ("120Hz", 120), ("144Hz", 144)] {
                                let sel = self.cfg.target_refresh_hz == hz;
                                let txt = if hz == 0 && self.device_info.max_refresh_hz > 0 {
                                    format!("Auto ({}Hz)", self.device_info.max_refresh_hz)
                                } else {
                                    lbl.to_string()
                                };
                                if ui.add(self.segmented_btn(p, &txt, sel)).clicked() {
                                    self.cfg.target_refresh_hz = hz;
                                    let _ = self.cfg.save();
                                }
                            }
                        }
                        if t.hyperos_only {
                            ui.label(RichText::new("HYPEROS").monospace().color(POCO_YELLOW).size(9.5).strong());
                        }
                        if t.experimental {
                            ui.label(RichText::new("EXPERIMENTAL").color(DANGER).size(9.5).strong());
                        }
                        if matches!(t.id, "exp_joyose_disable" | "exp_powerkeeper")
                            && ui
                                .add_enabled(!self.busy && self.adb.serial.is_some() && enabled_for_oem, Self::subtle_button(p, "Restore"))
                                .clicked()
                        {
                            restore_single = Some(t);
                        }
                    });
                    ui.indent(t.id, |ui| {
                        ui.label(RichText::new(t.description).color(p.text_secondary).size(11.5));
                    });
                    ui.add_space(6.0);
                    Self::hairline(p, ui);
                }
            }

            // Per-Game Android Game Mode & Resolution Downscaler
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("GAME OVERRIDE").color(DANGER).strong().size(10.5));
                ui.label(RichText::new("EXPERIMENTAL").color(WARNING).size(10.0).strong());
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Package:").color(p.text_secondary).size(11.5));
                ui.add(egui::TextEdit::singleline(&mut self.game_pkg).desired_width(200.0).hint_text("com.mobile.legends"));
                ui.add_space(6.0);
                for m in ["performance", "standard", "battery"] {
                    let act = self.game_mode == m;
                    if ui.add(self.segmented_btn(p, m, act)).clicked() {
                        self.game_mode = m.to_string();
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Scale:").color(p.text_secondary).size(11.5));
                for sc in ["1.0", "0.9", "0.85", "0.75", "0.65"] {
                    let act = self.game_downscale == sc;
                    if ui.add(self.segmented_btn(p, &format!("{}x", sc), act)).clicked() {
                        self.game_downscale = sc.to_string();
                    }
                }
                ui.add_space(8.0);
                ui.label(RichText::new("FPS:").color(p.text_secondary).size(11.5));
                for fps in ["120", "90", "60"] {
                    let act = self.game_fps == fps;
                    if ui.add(self.segmented_btn(p, fps, act)).clicked() {
                        self.game_fps = fps.to_string();
                    }
                }
                ui.add_space(8.0);
                let pkg = self.game_pkg.trim().to_string();
                let can = !self.busy && self.adb.serial.is_some() && !pkg.is_empty();
                if ui.add_enabled(can, self.accent_button("Apply Override")).clicked() {
                    let mode_num = match self.game_mode.as_str() {
                        "performance" => "2",
                        "battery" => "3",
                        _ => "1",
                    };
                    let overlay = format!(
                        "mode={},downscaleFactor={},fps={}",
                        mode_num, self.game_downscale, self.game_fps
                    );
                    let steps = vec![
                        (format!("Set game mode {} ({})", self.game_mode, pkg), vec!["shell".into(), "cmd".into(), "game".into(), "mode".into(), self.game_mode.clone(), pkg.clone()]),
                        (format!("Set game_overlay ({})", overlay), vec!["shell".into(), "device_config".into(), "put".into(), "game_overlay".into(), pkg.clone(), overlay]),
                    ];
                    self.run_batch(steps, format!("Game Override ({})", pkg), false);
                }
                if ui.add_enabled(can, Self::subtle_button(p, "Reset")).clicked() {
                    let steps = vec![
                        (format!("Reset game mode ({})", pkg), vec!["shell".into(), "cmd".into(), "game".into(), "mode".into(), "standard".into(), pkg.clone()]),
                        (format!("Clear game overlay ({})", pkg), vec!["shell".into(), "device_config".into(), "delete".into(), "game_overlay".into(), pkg.clone()]),
                    ];
                    self.run_batch(steps, format!("Reset Game Override ({})", pkg), false);
                }
            });

            ui.add_space(14.0);
            Self::hairline(p, ui);
            ui.add_space(12.0);

            // Doze Whitelist (Notifications)
            ui.label(RichText::new("DOZE WHITELIST (NOTIFICATIONS)").color(self.accent()).strong().size(10.5));
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                for (lbl, pkg) in [
                    ("WhatsApp", "com.whatsapp"),
                    ("Telegram", "org.telegram.messenger"),
                    ("Discord", "com.discord"),
                    ("Gmail", "com.google.android.gm"),
                ] {
                    if ui.add(Self::subtle_button(p, lbl)).clicked() {
                        self.notif_pkg = pkg.to_string();
                    }
                }
                ui.add(egui::TextEdit::singleline(&mut self.notif_pkg).desired_width(190.0).hint_text("Package name"));
                let pkg = self.notif_pkg.trim().to_string();
                let can = !self.busy && self.adb.serial.is_some() && !pkg.is_empty();
                if ui.add_enabled(can, self.accent_button("Whitelist App")).clicked() {
                    let adb = self.adb.clone();
                    let tx = self.tx.clone();
                    std::thread::spawn(move || {
                        let res = adb.whitelist_doze(&pkg);
                        let _ = tx.send(BgMsg::Log(format!("[Doze Whitelist] {}: {}", pkg, res.combined())));
                        let _ = tx.send(BgMsg::Status(if res.ok { format!("Whitelisted {} for instant notifications.", pkg) } else { "Whitelist failed.".into() }));
                    });
                }
            });
            ui.add_space(10.0);
        });

        if let Some(t) = restore_single {
            let steps: Vec<_> = t
                .revert_commands
                .iter()
                .map(|c| (format!("Restore {}", t.name), c.iter().map(|s| s.to_string()).collect()))
                .collect();
            self.run_batch(steps, format!("Restore {}", t.name), true);
        }

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let can_run = !self.busy && self.adb.serial.is_some();
            if ui.add_enabled(can_run, self.accent_button("Apply Selected Tweaks")).clicked() {
                let hz = self.effective_target_hz();
                let mut steps = Vec::new();
                for t in TWEAKS {
                    if *self.tweak_checked.get(t.id).unwrap_or(&false) {
                        steps.extend(build_tweak_commands(t, hz, is_hyperos));
                    }
                }
                if !steps.is_empty() {
                    self.run_batch(steps, "Apply Selected Tweaks".into(), true);
                }
            }
            if ui.add_enabled(can_run, Self::subtle_button(p, "Revert Selected")).clicked() {
                let mut steps = Vec::new();
                for t in TWEAKS {
                    if (!t.hyperos_only || is_hyperos) && *self.tweak_checked.get(t.id).unwrap_or(&false) {
                        for c in t.revert_commands {
                            steps.push((format!("Revert {}", t.name), c.iter().map(|s| s.to_string()).collect()));
                        }
                    }
                }
                if !steps.is_empty() {
                    self.run_batch(steps, "Revert Selected Tweaks".into(), true);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(can_run, Self::danger_outline_button("Revert All Defaults")).clicked() {
                    self.confirm_modal = Some((
                        "Revert All Tweaks".into(),
                        "Reset all tweaks back to stock defaults?".into(),
                        ConfirmAction::RevertAll,
                    ));
                }
            });
        });
    }

}
