use crate::app::{BgMsg, ConfirmAction, UapApp};
use crate::tweaks::MAINTENANCE_TASKS;
use eframe::egui::{self, CornerRadius, RichText};

impl UapApp {
    pub(crate) fn ui_toolbox(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.label(RichText::new("Toolbox & Wireless ADB").color(p.text_primary).size(21.0).strong());
            ui.add_space(10.0);
            Self::hairline(p, ui);

            // 1-Click Auto Wireless ADB (USB -> Wi-Fi) + Wireless QR Pairing (Zero-Cable)
            ui.add_space(12.0);
            Self::section_label(p, ui, "WIRELESS ADB");
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(!self.busy && self.adb.adb_path.is_some(), self.accent_button("Pair via QR Code")).clicked() {
                    self.start_qr_pairing();
                }
                if ui.add_enabled(!self.busy && self.adb.serial.is_some(), Self::subtle_button(p, "Auto-Connect Wi-Fi (USB)")).clicked() {
                    self.auto_connect_wireless();
                }
                ui.add_space(6.0);
                ui.add(egui::TextEdit::singleline(&mut self.wifi_ip).desired_width(210.0).hint_text("IPv4 or [IPv6]:5555"));
                if ui.add_enabled(!self.busy && !self.wifi_ip.trim().is_empty(), Self::subtle_button(p, "Connect")).clicked() {
                    let adb = self.adb.clone();
                    let ip = self.wifi_ip.clone();
                    let tx = self.tx.clone();
                    std::thread::spawn(move || {
                        let res = adb.connect_wireless(&ip);
                        let _ = tx.send(BgMsg::Log(format!("[Wireless ADB] {}", res.combined())));
                        let _ = tx.send(BgMsg::Status(if res.ok { format!("Connected to {}", ip) } else { "Wireless connect failed.".into() }));
                    });
                }
            });

            ui.add_space(14.0);
            Self::hairline(p, ui);
            ui.add_space(12.0);

            // APK Sideloader & Reboot Controls
            Self::section_label(p, ui, "DEVICE UTILITIES & POWER");
            ui.horizontal_wrapped(|ui| {
                let connected = !self.busy && self.adb.serial.is_some();
                if ui.add_enabled(connected, Self::subtle_button(p, "Install APK...")).clicked() {
                    if let Some(path) = rfd::FileDialog::new().add_filter("Android Package", &["apk"]).pick_file() {
                        let adb = self.adb.clone();
                        let tx = self.tx.clone();
                        std::thread::spawn(move || {
                            let _ = tx.send(BgMsg::Busy(true));
                            let _ = tx.send(BgMsg::Status(format!("Installing {}...", path.file_name().unwrap_or_default().to_string_lossy())));
                            let res = adb.install_apk(&path);
                            let _ = tx.send(BgMsg::Log(format!("[APK Install] {}", res.combined())));
                            let _ = tx.send(BgMsg::Status(if res.ok { "APK installed successfully.".into() } else { "APK install failed.".into() }));
                            let _ = tx.send(BgMsg::Busy(false));
                        });
                    }
                }
                ui.add_space(8.0);
                for (lbl, mode) in [("Reboot System", "system"), ("Reboot Recovery", "recovery"), ("Reboot Fastboot", "bootloader")] {
                    if ui.add_enabled(connected, Self::subtle_button(p, lbl)).clicked() {
                        self.confirm_modal = Some((
                            lbl.into(),
                            format!("{} on {} now?", lbl, self.device_info.model),
                            ConfirmAction::Reboot(mode.into()),
                        ));
                    }
                }
                ui.add_space(8.0);
                if ui.add_enabled(connected, Self::danger_outline_button("Exit Dev Mode (Banking / App Safe)")).clicked() {
                    self.confirm_modal = Some((
                        "Exit Developer Mode".into(),
                        "Turn off Wireless Debugging, USB Debugging, and Developer Options so banking, e-wallet, government, and anti-cheat apps work normally again?\n\nNote: This disconnects UAP. If you used Wireless ADB (TCP/IP 5555), restart your phone once to fully close the port.".into(),
                        ConfirmAction::ExitDevMode,
                    ));
                }
            });

            ui.add_space(14.0);
            Self::hairline(p, ui);
            ui.add_space(12.0);

            // Maintenance Tasks
            Self::section_label(p, ui, "MAINTENANCE");
            for task in MAINTENANCE_TASKS {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(task.name).color(p.text_primary).strong().size(13.0));
                            ui.label(RichText::new(format!("· Est. {}", task.estimated_time)).color(p.text_muted).size(11.0));
                        });
                        ui.label(RichText::new(task.description).color(p.text_secondary).size(11.5));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add_enabled(!self.busy && self.adb.serial.is_some(), Self::outline_button(p, "Run", false)).clicked() {
                            let steps = task
                                .commands
                                .iter()
                                .map(|c| (task.name.to_string(), c.iter().map(|s| s.to_string()).collect()))
                                .collect();
                            self.run_batch(steps, task.name.to_string(), false);
                        }
                    });
                });
                ui.add_space(6.0);
                Self::hairline(p, ui);
            }

            ui.add_space(14.0);

            // Advanced Quick ADB Shell
            Self::section_label(p, ui, "ADB SHELL");
            ui.horizontal(|ui| {
                let enter = ui
                    .add(egui::TextEdit::singleline(&mut self.quick_shell_cmd).desired_width(360.0).hint_text("e.g. getprop ro.mi.os.version.name"))
                    .lost_focus()
                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let can = !self.busy && self.adb.serial.is_some() && !self.quick_shell_cmd.trim().is_empty();
                if (enter && can) || ui.add_enabled(can, Self::subtle_button(p, "Execute")).clicked() {
                    let cmd_str = self.quick_shell_cmd.trim().to_string();
                    let adb = self.adb.clone();
                    let tx = self.tx.clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(BgMsg::Log(format!("[Shell] $ {}", cmd_str)));
                        let res = adb.shell(&[&cmd_str]);
                        let out = res.combined();
                        let _ = tx.send(BgMsg::ShellOutput(if out.is_empty() { "(no output)".into() } else { out.clone() }));
                        let _ = tx.send(BgMsg::Log(format!("  -> {}", out.lines().next().unwrap_or("OK"))));
                    });
                }
            });
            if !self.quick_shell_out.is_empty() {
                ui.add_space(6.0);
                egui::Frame::NONE
                    .fill(p.plot_bg)
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.style_mut().interaction.selectable_labels = true;
                        ui.label(RichText::new(&self.quick_shell_out).monospace().color(p.text_primary).size(11.0));
                    });
            }
            ui.add_space(10.0);
        });
    }

}
