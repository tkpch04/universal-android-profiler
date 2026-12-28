use crate::app::{ConfirmAction, UapApp};
use crate::debloater::{export_debloat_profile, import_debloat_profile, CURATED_BLOAT};
use crate::theme::{SUCCESS, WARNING};
use eframe::egui::{self, RichText};

impl UapApp {
    pub(crate) fn ui_debloater(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Package Debloater").color(p.text_primary).size(21.0).strong());
            ui.label(RichText::new("Core & HyperOS Protected").color(SUCCESS).size(11.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(!self.busy && self.adb.serial.is_some(), self.accent_button("Scan Installed")).clicked() {
                    self.scan_bloat();
                }
            });
        });
        ui.add_space(8.0);

        ui.horizontal_wrapped(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.bloat_search).desired_width(210.0).hint_text("Search package..."));
            for r in ["All", "Safe", "Optional"] {
                let act = self.bloat_risk_filter == r;
                if ui.add(self.segmented_btn(p, r, act)).clicked() {
                    self.bloat_risk_filter = r.to_string();
                }
            }
            if ui.add(Self::subtle_button(p, "Select Safe")).clicked() {
                for b in CURATED_BLOAT {
                    let st = self.package_states.get(b.package).map(|s| s.as_str()).unwrap_or("");
                    if b.risk == "Safe" && (st.is_empty() || st == "Installed") {
                        self.bloat_checked.insert(b.package.to_string(), true);
                    }
                }
            }
            if ui.add(Self::subtle_button(p, "Clear")).clicked() {
                for v in self.bloat_checked.values_mut() {
                    *v = false;
                }
            }
            if ui.add(Self::subtle_button(p, "Backup List")).clicked() {
                let pkgs: Vec<String> = CURATED_BLOAT
                    .iter()
                    .filter(|b| {
                        *self.bloat_checked.get(b.package).unwrap_or(&false)
                            || matches!(self.package_states.get(b.package).map(|s| s.as_str()), Some("Removed") | Some("Disabled"))
                    })
                    .map(|b| b.package.to_string())
                    .collect();
                let fname = format!("uap_debloat_{}.json", chrono::Local::now().format("%Y%m%d_%H%M%S"));
                let path = self.cfg.snapshots_dir().join(&fname);
                match export_debloat_profile(&self.device_info.model, &pkgs, &path) {
                    Ok(_) => {
                        self.push_log(format!("[OK] Backed up {} packages to {}", pkgs.len(), path.display()));
                        self.status_text = format!("Backed up {} packages ({})", pkgs.len(), fname);
                    }
                    Err(e) => self.push_log(format!("[ERROR] Backup failed: {}", e)),
                }
            }
            if ui.add(Self::subtle_button(p, "Import List")).clicked() {
                if let Some(path) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file() {
                    match import_debloat_profile(&path) {
                        Ok(pkgs) => {
                            for v in self.bloat_checked.values_mut() {
                                *v = false;
                            }
                            for pkg in &pkgs {
                                self.bloat_checked.insert(pkg.clone(), true);
                            }
                            self.push_log(format!("[OK] Imported {} packages from profile.", pkgs.len()));
                            self.status_text = format!("Selected {} packages from profile.", pkgs.len());
                        }
                        Err(e) => self.push_log(format!("[ERROR] Import failed: {}", e)),
                    }
                }
            }
        });
        ui.add_space(8.0);
        Self::hairline(p, ui);

        let q = self.bloat_search.trim().to_lowercase();
        egui::ScrollArea::vertical().max_height(ui.available_height() - 52.0).show(ui, |ui| {
            for b in CURATED_BLOAT {
                if self.bloat_risk_filter != "All" && b.risk != self.bloat_risk_filter {
                    continue;
                }
                if !q.is_empty()
                    && !b.label.to_lowercase().contains(&q)
                    && !b.package.to_lowercase().contains(&q)
                    && !b.description.to_lowercase().contains(&q)
                {
                    continue;
                }
                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    let chk = self.bloat_checked.entry(b.package.to_string()).or_insert(false);
                    ui.checkbox(chk, "");
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(b.label).color(p.text_primary).strong().size(12.5));
                            ui.label(RichText::new(b.package).monospace().color(p.text_muted).size(11.0));
                        });
                        ui.label(RichText::new(b.description).color(p.text_secondary).size(11.0));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let st = self.package_states.get(b.package).map(|s| s.as_str()).unwrap_or("Not Scanned");
                        let st_col = match st {
                            "Installed" => WARNING,
                            "Disabled" => p.text_secondary,
                            "Removed" => SUCCESS,
                            _ => p.text_muted,
                        };
                        ui.label(RichText::new(st).color(st_col).strong().size(11.0));
                        ui.add_space(10.0);
                        let r_col = if b.risk == "Safe" { SUCCESS } else { p.text_muted };
                        ui.label(RichText::new(b.risk.to_uppercase()).color(r_col).size(10.0).strong());
                    });
                });
                ui.add_space(5.0);
                Self::hairline(p, ui);
            }
        });

        ui.add_space(8.0);
        let selected_pkgs: Vec<String> = CURATED_BLOAT
            .iter()
            .filter(|b| *self.bloat_checked.get(b.package).unwrap_or(&false))
            .map(|b| b.package.to_string())
            .collect();
        ui.horizontal(|ui| {
            let can = !self.busy && self.adb.serial.is_some() && !selected_pkgs.is_empty();
            if ui.add_enabled(can, self.accent_button("Disable (Auto-Fallback)")).clicked() {
                self.confirm_modal = Some((
                    "Confirm Disable".into(),
                    format!("Disable {} selected package(s) on {}?", selected_pkgs.len(), self.device_info.model),
                    ConfirmAction::Debloat("disable".into(), selected_pkgs.clone()),
                ));
            }
            if ui.add_enabled(can, Self::danger_outline_button("Uninstall (User 0)")).clicked() {
                self.confirm_modal = Some((
                    "Confirm Uninstall (User 0)".into(),
                    format!("Uninstall {} selected package(s) for user 0?", selected_pkgs.len()),
                    ConfirmAction::Debloat("uninstall".into(), selected_pkgs.clone()),
                ));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(can, Self::subtle_button(p, "Restore Selected")).clicked() {
                    self.confirm_modal = Some((
                        "Confirm Restore".into(),
                        format!("Restore {} selected package(s)?", selected_pkgs.len()),
                        ConfirmAction::Debloat("restore".into(), selected_pkgs.clone()),
                    ));
                }
            });
        });
    }

}
