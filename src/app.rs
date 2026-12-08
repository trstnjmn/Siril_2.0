use anyhow::Result;
use eframe::egui::{self, Color32, TextureHandle};

use crate::backend::{detect, runner};
use crate::fits;
use crate::ui::folder_picker::{home_dir, FolderPicker};
use crate::workflow::model::{
    count_images, CameraKind, Project, Settings, StepId, StepStatus,
};
use crate::workflow::steps::{all_steps, build_script, commands_for};

/// Die beiden Startkarten als echte Buttons.
/// `ui.group()` liefert nur eine hover-Response – `clicked()` wäre dort immer false.
fn welcome_cards(ui: &mut egui::Ui) -> (egui::Response, egui::Response) {
    let card = |ui: &mut egui::Ui, title: &str, body: &str| {
        let text = format!("{title}\n\n{body}");
        ui.add(
            egui::Button::new(egui::RichText::new(text).size(14.0))
                .min_size(egui::vec2(290.0, 140.0)),
        )
    };

    let new = card(
        ui,
        "🚀 Neues Projekt",
        "Bilder ordnen, kalibrieren,\nausrichten und stapeln.\nDer Assistent erklärt jeden Schritt.",
    );
    let cont = card(
        ui,
        "▶ Projekt fortsetzen",
        "Ein begonnenes Projekt öffnen\nund dort weitermachen,\nwo du aufgehört hast.",
    );
    (new, cont)
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum Screen {
    Welcome,
    NewProject,
    Wizard,
}

pub struct App {
    screen: Screen,
    project: Option<Project>,
    settings: Settings,
    statuses: Vec<StepStatus>,
    current_step: usize,
    log: String,
    script: String,
    job: Option<runner::Job>,

    // Formular für neues Projekt
    root_text: String,
    camera: CameraKind,
    target: String,
    siril_text: String,
    picker: Option<FolderPicker>,
    picker_open: bool,

    result_texture: Option<TextureHandle>,
    result_info: String,
    error: Option<String>,
    notice: Option<String>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        let settings = Settings::load();
        let mut project = None;
        if let Some(root) = settings.last_project.clone() {
            if let Ok(p) = Project::load(&root) {
                project = Some(p);
            }
        }

        let siril_text = settings
            .siril_cli
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| {
                detect::find_siril_cli(None)
                    .map(|p| p.display().to_string())
                    .unwrap_or_default()
            });

        let root_text = project
            .as_ref()
            .map(|p| p.root.display().to_string())
            .unwrap_or_else(|| home_dir().display().to_string());
        let camera = project.as_ref().map(|p| p.camera).unwrap_or_default();
        let target = project
            .as_ref()
            .map(|p| p.target_name.clone())
            .unwrap_or_else(|| "Nebel".to_string());

        let screen = if project.is_some() {
            Screen::Wizard
        } else {
            Screen::Welcome
        };

        Self {
            screen,
            project,
            settings,
            statuses: vec![StepStatus::Todo; 8],
            current_step: 0,
            log: String::new(),
            script: String::new(),
            job: None,
            root_text,
            camera,
            target,
            siril_text,
            picker: None,
            picker_open: false,
            result_texture: None,
            result_info: String::new(),
            error: None,
            notice: None,
        }
    }

    fn siril_status(&self) -> (Color32, &'static str) {
        if self.settings.demo_mode {
            return (Color32::from_rgb(110, 200, 140), "Demo-Modus aktiv");
        }
        if detect::find_siril_cli(self.settings.siril_cli.as_deref()).is_ok() {
            (Color32::from_rgb(110, 200, 140), "siril-cli bereit")
        } else {
            (Color32::from_rgb(230, 110, 110), "siril-cli nicht gefunden")
        }
    }

    fn resolved_siril(&self) -> Result<std::path::PathBuf> {
        detect::find_siril_cli(self.settings.siril_cli.as_deref())
    }

    fn persist(&self) {
        self.settings.save();
        if let Some(p) = &self.project {
            let _ = p.save();
        }
    }

    fn done_count(&self) -> usize {
        self.statuses
            .iter()
            .filter(|s| **s == StepStatus::Done || **s == StepStatus::Skipped)
            .count()
    }

    fn run_current_step(&mut self) {
        let Some(project) = self.project.clone() else {
            return;
        };
        if self.job.is_some() {
            self.notice = Some("Ein Schritt läuft noch – bitte warten.".to_string());
            return;
        }

        let id = StepId::ALL[self.current_step];
        let commands = commands_for(id, &project, &self.settings);
        let script = build_script(&commands);
        self.script = script.clone();
        self.log.clear();
        self.error = None;

        if self.settings.demo_mode {
            self.log
                .push_str("[Demo] Simulierter Lauf – es wurde kein Siril gestartet.\n");
            for command in &commands {
                self.log.push_str(&format!("> {command}\n"));
            }
            self.log.push_str("[Demo] Schritt erfolgreich abgeschlossen.\n");
            self.statuses[self.current_step] = StepStatus::Done;
            self.notice = Some("Demo-Schritt abgeschlossen.".to_string());
            self.persist();
            return;
        }

        match self.resolved_siril().and_then(|exe| {
            runner::start(&exe, &project.root, &script, id)
        }) {
            Ok(job) => {
                self.log.push_str(&format!(
                    "Starte siril-cli für: {}\n",
                    all_steps()[self.current_step].title
                ));
                self.job = Some(job);
                self.statuses[self.current_step] = StepStatus::Running;
            }
            Err(e) => {
                self.error = Some(format!("{e}\n\n{}", detect::install_hint()));
                self.statuses[self.current_step] = StepStatus::Failed;
            }
        }
    }

    fn skip_current_step(&mut self) {
        self.statuses[self.current_step] = StepStatus::Skipped;
        if self.current_step + 1 < 8 {
            self.current_step += 1;
        }
        self.persist();
    }

    fn poll_job(&mut self, ctx: &egui::Context) {
        let mut finished: Option<(usize, bool)> = None;
        if let Some(job) = self.job.as_mut() {
            loop {
                match job.rx.try_recv() {
                    Ok(runner::JobEvent::Line(line)) => {
                        self.log.push_str(&line);
                        self.log.push('\n');
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                }
            }
            if let Ok(Some(status)) = job.child.try_wait() {
                finished = Some((job.step.index(), status.success()));
            }
        }

        if let Some((idx, success)) = finished {
            self.job = None;
            self.statuses[idx] = if success {
                StepStatus::Done
            } else {
                StepStatus::Failed
            };
            if !success {
                self.error = Some(
                    "siril-cli meldete einen Fehler. Bitte die Ausgabe unten prüfen.".to_string(),
                );
            } else {
                self.notice = Some(format!(
                    "Schritt {} abgeschlossen.",
                    all_steps()[idx].title
                ));
                if idx == StepId::Stack.index() || idx == StepId::Finish.index() {
                    self.result_texture = None;
                    self.result_info.clear();
                }
            }
            self.persist();
        }

        if self.job.is_some() {
            ctx.request_repaint();
        }
    }

    fn load_result(&mut self, ctx: &egui::Context) {
        let Some(project) = &self.project else {
            return;
        };
        let mut path = project.root.join("process/result.fit");
        if !path.is_file() {
            path = project.root.join("process/result.fits");
        }
        match fits::load_preview(&path, 1400) {
            Ok((image, info)) => {
                self.result_texture = Some(ctx.load_texture(
                    "stack-ergebnis",
                    image,
                    egui::TextureOptions::default(),
                ));
                self.result_info = info;
                self.error = None;
            }
            Err(e) => {
                self.result_info = format!("Keine Vorschau: {e}");
                self.result_texture = None;
            }
        }
    }

    fn top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading("Siril Guide");
                ui.separator();
                if let Some(p) = &self.project {
                    ui.label(format!("Projekt: {}", p.safe_name()));
                } else {
                    ui.label("Astro-Stacking leicht gemacht");
                }
                ui.separator();
                let (color, text) = self.siril_status();
                ui.colored_label(color, text);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("⚙ Projekt / Einstellungen").clicked() {
                        self.screen = Screen::NewProject;
                        self.error = None;
                    }
                    if self.project.is_some() && ui.button("🏠 Start").clicked() {
                        self.screen = Screen::Welcome;
                    }
                    if ui
                        .checkbox(&mut self.settings.demo_mode, "Demo")
                        .changed()
                    {
                        self.persist();
                    }
                });
            });
        });
    }

    fn side_panel(&mut self, ctx: &egui::Context) {
        if self.screen != Screen::Wizard {
            return;
        }
        egui::SidePanel::left("steps")
            .resizable(false)
            .exact_width(230.0)
            .show(ctx, |ui| {
                ui.heading("Dein Workflow");
                ui.separator();
                for (i, def) in all_steps().iter().enumerate() {
                    let label = format!("{} {}", self.statuses[i].icon(), def.title);
                    if ui.selectable_label(self.current_step == i, label).clicked() {
                        self.current_step = i;
                        self.error = None;
                    }
                }
                ui.separator();
                let progress = self.done_count() as f32 / 8.0;
                ui.add(
                    egui::ProgressBar::new(progress)
                        .text(format!("{}/8 Schritte erledigt", self.done_count())),
                );
                ui.add_space(6.0);
                ui.label("Klicke auf einen Schritt, um die Erklärung zu lesen.");
            });
    }

    fn log_panel(&mut self, ctx: &egui::Context) {
        if self.screen != Screen::Wizard {
            return;
        }
        egui::TopBottomPanel::bottom("log").resizable(true).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Siril-Ausgabe");
                if ui.button("Leeren").clicked() {
                    self.log.clear();
                }
                if self.job.is_some() {
                    ui.spinner();
                    ui.label("läuft …");
                }
            });
            egui::ScrollArea::vertical()
                .stick_to_bottom(true)
                .max_height(160.0)
                .show(ui, |ui| {
                    ui.monospace(&self.log);
                });
        });
    }

    fn welcome_screen(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(50.0);
                ui.heading("Willkommen bei Siril Guide");
                ui.add_space(8.0);
                ui.label(
                    "Dieser Assistent führt dich Schritt für Schritt durch die Bildbearbeitung.\n\
                     Du musst keine Befehle kennen – bei jedem Schritt siehst du trotzdem, was passiert.",
                );
                ui.add_space(30.0);
            });

            ui.horizontal(|ui| {
                let (new, cont) = welcome_cards(ui);
                if new.clicked() {
                    self.screen = Screen::NewProject;
                    self.error = None;
                }
                if cont.clicked() {
                    if let Some(root) = self.settings.last_project.clone() {
                        match Project::load(&root) {
                            Ok(p) => {
                                self.project = Some(p);
                                self.screen = Screen::Wizard;
                                self.error = None;
                            }
                            Err(e) => self.error = Some(e.to_string()),
                        }
                    } else {
                        self.error = Some("Noch kein Projekt gespeichert.".to_string());
                    }
                }
            });

            ui.add_space(25.0);
            ui.vertical_centered(|ui| {
                ui.label("Voraussetzung: Siril (mit siril-cli) von siril.org installiert.");
                ui.label("Zum Ausprobieren gibt es oben den Demo-Modus – ganz ohne Installation.");
            });
            self.show_messages(ui);
        });
    }

    fn new_project_screen(&mut self, ctx: &egui::Context) {
        if self.picker_open {
            if let Some(picker) = self.picker.as_mut() {
                if let Some(path) = picker.show(ctx, "Projektordner wählen", &mut self.picker_open) {
                    self.root_text = path.display().to_string();
                }
            }
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("Neues Projekt einrichten");
            ui.label("Wähle einen Ordner mit den vier Unterordnern biases/, flats/, darks/ und lights/.");
            ui.add_space(10.0);

            egui::Grid::new("project_grid")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Projektordner:");
                    ui.horizontal(|ui| {
                        ui.text_edit_singleline(&mut self.root_text);
                        if ui.button("📁 Wählen").clicked() {
                            let start = std::path::PathBuf::from(&self.root_text);
                            let start = if start.is_dir() { start } else { home_dir() };
                            self.picker = Some(FolderPicker::new(start));
                            self.picker_open = true;
                        }
                    });
                    ui.end_row();

                    ui.label("Kamera:");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut self.camera, CameraKind::Osc, CameraKind::Osc.label());
                        ui.radio_value(&mut self.camera, CameraKind::Mono, CameraKind::Mono.label());
                    });
                    ui.end_row();

                    ui.label("Projektname:");
                    ui.text_edit_singleline(&mut self.target);
                    ui.end_row();

                    ui.label("siril-cli:");
                    ui.horizontal(|ui| {
                        if ui.text_edit_singleline(&mut self.siril_text).changed() {
                            self.settings.siril_cli = if self.siril_text.trim().is_empty() {
                                None
                            } else {
                                Some(std::path::PathBuf::from(self.siril_text.trim()))
                            };
                            self.persist();
                        }
                        if ui.button("Suchen").clicked() {
                            match detect::find_siril_cli(None) {
                                Ok(p) => {
                                    self.siril_text = p.display().to_string();
                                    self.settings.siril_cli = Some(p);
                                    self.persist();
                                }
                                Err(e) => self.error = Some(e.to_string()),
                            }
                        }
                    });
                    ui.end_row();

                    ui.label("Ausreißer-Ablehnung:");
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut self.settings.reject_low).speed(0.1));
                        ui.label("untere /");
                        ui.add(egui::DragValue::new(&mut self.settings.reject_high).speed(0.1));
                        ui.label("obere Sigma (Standard 3/3)");
                    });
                    ui.end_row();

                    ui.label("Optionen:");
                    ui.horizontal(|ui| {
                        if ui.checkbox(&mut self.settings.flip, "Bild drehen").changed() {
                            self.persist();
                        }
                        if ui
                            .checkbox(&mut self.settings.stretch, "Am Ende stretchen")
                            .changed()
                        {
                            self.persist();
                        }
                    });
                    ui.end_row();
                });

            ui.add_space(12.0);
            ui.separator();
            ui.heading("Gefundene Aufnahmen");
            let root = std::path::PathBuf::from(&self.root_text);
            let series = [
                ("Bias", "biases", count_images(&root.join("biases"))),
                ("Flat", "flats", count_images(&root.join("flats"))),
                ("Dark", "darks", count_images(&root.join("darks"))),
                ("Light", "lights", count_images(&root.join("lights"))),
            ];
            for (name, dir, count) in series {
                ui.horizontal(|ui| {
                    let icon = if count > 0 { "✅" } else { "⚠️" };
                    ui.label(format!("{icon} {name} ({dir}/): {count} Dateien"));
                });
            }
            ui.small("Fehlende Kalibrier-Serien werden automatisch übersprungen.");

            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if ui.button("⬅ Zurück").clicked() {
                    self.screen = Screen::Welcome;
                }
                if ui.button("✅ Projekt starten").clicked() {
                    match Project::discover(root.clone(), self.camera, self.target.clone()) {
                        Ok(project) => {
                            self.project = Some(project);
                            self.settings.last_project = Some(root);
                            self.statuses = vec![StepStatus::Todo; 8];
                            self.current_step = 0;
                            self.log.clear();
                            self.result_texture = None;
                            self.screen = Screen::Wizard;
                            self.error = None;
                            self.persist();
                        }
                        Err(e) => self.error = Some(e.to_string()),
                    }
                }
            });
            self.show_messages(ui);
        });
    }

    fn wizard_screen(&mut self, ctx: &egui::Context) {
        let Some(project) = self.project.clone() else {
            self.screen = Screen::Welcome;
            return;
        };
        let steps = all_steps();
        let def = &steps[self.current_step];
        let id = def.id;

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading(format!("Schritt {}/8: {}", self.current_step + 1, def.title));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(format!("{} Aufnahmen", project.light_count));
                });
            });
            ui.add_space(6.0);
            ui.label(def.purpose);
            ui.add_space(8.0);

            ui.collapsing("❓ Warum ist das wichtig?", |ui| {
                ui.label(def.why);
            });
            ui.collapsing("📋 Was du brauchst", |ui| {
                ui.label(def.needs);
            });
            ui.collapsing("💡 Tipp", |ui| {
                ui.label(def.tip);
            });

            let missing = project.missing_series();
            if !missing.is_empty() && self.current_step < StepId::Calibrate.index() {
                ui.colored_label(
                    Color32::from_rgb(230, 180, 90),
                    format!("Nicht vorhanden: {}. Diese Schritte kannst du überspringen.", missing.join(", ")),
                );
            }

            ui.add_space(10.0);
            ui.separator();
            ui.label("Befehle, die Siril ausführt (zum Nachvollziehen):");
            if self.script.is_empty() {
                self.script = build_script(&commands_for(id, &project, &self.settings));
            }
            egui::Frame::none()
                .fill(ui.visuals().code_bg_color)
                .inner_margin(6.0)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(120.0)
                        .show(ui, |ui| ui.monospace(&self.script));
                });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let busy = self.job.is_some();
                let run = ui.add_enabled(
                    !busy,
                    egui::Button::new("▶ Schritt ausführen").fill(Color32::from_rgb(40, 110, 80)),
                );
                if run.clicked() {
                    self.run_current_step();
                }
                let skip_label = if project.is_optional(id) {
                    "⏭ Nicht vorhanden – überspringen"
                } else {
                    "⏭ Überspringen"
                };
                if ui.button(skip_label).clicked() {
                    self.skip_current_step();
                }
                if self.current_step > 0 && ui.button("⬅ Zurück").clicked() {
                    self.current_step -= 1;
                    self.error = None;
                }
                if self.current_step + 1 < 8 && ui.button("Weiter ➡").clicked() {
                    self.current_step += 1;
                    self.error = None;
                }
            });

            if id == StepId::Stack || id == StepId::Finish {
                ui.add_space(12.0);
                ui.separator();
                ui.heading("Ergebnis");
                if self.statuses[StepId::Stack.index()] != StepStatus::Done {
                    ui.label("Stapeln zuerst ausführen, dann erscheint hier die Vorschau.");
                } else if let Some(texture) = &self.result_texture {
                    ui.label(&self.result_info);
                    ui.add(egui::Image::new((texture.id(), texture.size_vec2())).max_size(
                        egui::vec2(ui.available_width(), 420.0),
                    ));
                } else {
                    if ui.button("🖼 Ergebnis anzeigen").clicked() {
                        self.load_result(ctx);
                    }
                    if !self.result_info.is_empty() {
                        ui.colored_label(Color32::from_rgb(230, 110, 110), &self.result_info);
                    }
                }
                let out = project.root.join(format!("{}_final.fit", project.safe_name()));
                ui.label(format!("Gespeichert als: {}", out.display()));
            }

            self.show_messages(ui);
        });
    }

    fn show_messages(&mut self, ui: &mut egui::Ui) {
        let error = self.error.clone();
        if let Some(err) = error {
            ui.add_space(8.0);
            egui::Frame::none()
                .fill(Color32::from_rgb(70, 25, 25))
                .inner_margin(8.0)
                .show(ui, |ui| {
                    ui.colored_label(Color32::from_rgb(255, 160, 160), &err);
                });
            if ui.button("Schließen").clicked() {
                self.error = None;
            }
        }
        let notice = self.notice.clone();
        if let Some(text) = notice {
            ui.add_space(8.0);
            ui.colored_label(Color32::from_rgb(140, 220, 160), &text);
            if ui.button("OK").clicked() {
                self.notice = None;
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_job(ctx);
        self.top_bar(ctx);
        self.side_panel(ctx);
        self.log_panel(ctx);
        match self.screen {
            Screen::Welcome => self.welcome_screen(ctx),
            Screen::NewProject => self.new_project_screen(ctx),
            Screen::Wizard => self.wizard_screen(ctx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn input_with_click(pos: Option<egui::Pos2>) -> egui::RawInput {
        let mut input = egui::RawInput::default();
        input.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(900.0, 650.0),
        ));
        if let Some(pos) = pos {
            input.events = vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Default::default(),
                },
            ];
        }
        input
    }

    /// Regressionstest: die Startkarten müssen echte, klickbare Buttons sein.
    /// Früher wurde `ui.group()` verwendet, dessen Response nie `clicked()` liefert.
    #[test]
    fn welcome_cards_reagieren_auf_klick() {
        let ctx = egui::Context::default();
        let captured = Arc::new(Mutex::new(None));
        let c1 = captured.clone();

        let _ = ctx.run(input_with_click(None), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let (new, cont) = welcome_cards(ui);
                *c1.lock().unwrap() = Some((new.rect, cont.rect));
            });
        });

        let (new_rect, _) = captured.lock().unwrap().unwrap();
        let center = new_rect.center();

        let clicked = Arc::new(Mutex::new(false));
        let c2 = clicked.clone();
        let _ = ctx.run(input_with_click(Some(center)), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let (new, _) = welcome_cards(ui);
                *c2.lock().unwrap() = new.clicked();
            });
        });

        assert!(
            *clicked.lock().unwrap(),
            "Der Button 'Neues Projekt' muss anklickbar sein"
        );
    }
}
