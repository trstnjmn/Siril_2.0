use anyhow::Result;
use eframe::egui::{self, Color32, TextureHandle};

use crate::backend::{detect, runner};
use crate::fits::{self, Stretch};
use crate::i18n::{strings, Strings};
use crate::ui::folder_picker::{home_dir, FolderPicker};
use crate::ui::theme;
use crate::update::{self, UpdateInfo};
use std::sync::mpsc::{channel, Receiver};
use crate::workflow::model::{
    count_images, find_light_dir, find_series_dir, CameraKind, Project, Settings, StepId, StepStatus,
};
use crate::workflow::steps::{all_steps, build_script, commands_for};

/// Die beiden Startkarten als echte Buttons.
/// `ui.group()` liefert nur eine hover-Response – `clicked()` wäre dort immer false.
fn welcome_cards(ui: &mut egui::Ui, t: &Strings) -> (egui::Response, egui::Response) {
    let card = |ui: &mut egui::Ui, title: &str, body: &str| {
        let text = format!("{title}\n\n{body}");
        ui.add(
            egui::Button::new(egui::RichText::new(text).size(14.0))
                .fill(theme::soft_fill(ui))
                .rounding(egui::Rounding::same(12.0))
                .min_size(egui::vec2(290.0, 140.0)),
        )
    };

    let new = card(ui, t.new_card_title, t.new_card_body);
    let cont = card(ui, t.cont_card_title, t.cont_card_body);
    (new, cont)
}

/// Ersetzt "{}" in einem übersetzten Template (Rust erlaubt keine format!-Strings).
fn fill(template: &str, value: &str) -> String {
    template.replacen("{}", value, 1)
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum Screen {
    Welcome,
    NewProject,
    Wizard,
    InstallGuide,
    ResultViewer,
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum ExportFormat {
    Png,
    Jpg,
    Tiff16,
}

impl ExportFormat {
    fn label(self) -> &'static str {
        match self {
            ExportFormat::Png => "PNG",
            ExportFormat::Jpg => "JPEG",
            ExportFormat::Tiff16 => "TIFF (16-Bit)",
        }
    }
}

enum UpdateResult {
    Found(UpdateInfo),
    UpToDate,
    Error(String),
}

#[derive(Clone)]
struct SeriesScan {
    root: String,
    bias: Option<(String, usize)>,
    flat: Option<(String, usize)>,
    dark: Option<(String, usize)>,
    light: (String, usize),
}

/// Ordner und Bilder werden nur einmal pro Pfad gezählt – nicht bei jedem Frame.
fn scan_series(root_text: &str) -> SeriesScan {
    let root = std::path::PathBuf::from(root_text);
    let bias_dir = find_series_dir(&root, &["biases", "bias", "biasframes"]);
    let flat_dir = find_series_dir(&root, &["flats", "flat", "flatframes"]);
    let dark_dir = find_series_dir(&root, &["darks", "dark", "darkframes"]);
    let light_dir = find_light_dir(&root, &[&bias_dir, &flat_dir, &dark_dir]);
    SeriesScan {
        root: root_text.to_string(),
        bias: bias_dir.map(|d| {
            let count = count_images(&root.join(&d));
            (d, count)
        }),
        flat: flat_dir.map(|d| {
            let count = count_images(&root.join(&d));
            (d, count)
        }),
        dark: dark_dir.map(|d| {
            let count = count_images(&root.join(&d));
            (d, count)
        }),
        light: (light_dir.clone(), count_images(&root.join(light_dir))),
    }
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
    viewer_texture: Option<TextureHandle>,
    viewer_info: String,
    viewer_params: Stretch,
    viewer_format: ExportFormat,
    logo: Option<TextureHandle>,
    result_info: String,
    error: Option<String>,
    notice: Option<String>,

    update_repo_text: String,
    update_status: String,
    update_result: Option<UpdateInfo>,
    update_rx: Option<Receiver<UpdateResult>>,
    update_manual: bool,
    siril_available: bool,
    series_scan: Option<SeriesScan>,
    auto_running: bool,
    auto_index: usize,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let settings = Settings::load();
        let update_repo_text = settings.update_repo.clone();
        let viewer_params = settings.stretch_params;
        // Nur einmal beim Start suchen – nicht bei jedem Frame.
        let siril_available = detect::find_siril_cli(settings.siril_cli.as_deref()).is_ok();
        theme::apply(&cc.egui_ctx, settings.dark_mode);
        let mut project = None;
        if let Some(root) = settings.last_project.clone() {
            if let Ok(saved) = Project::load(&root) {
                // Beim Start neu analysieren: Zähler und Staging können sich
                // geändert haben (andere Auflösung, neue Dateien, ...).
                let refreshed = Project::discover(
                    root,
                    saved.camera,
                    saved.target_name.clone(),
                )
                .unwrap_or(saved);
                project = Some(refreshed);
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

        let logo = image::load_from_memory(include_bytes!("../assets/logo.png"))
            .ok()
            .map(|img| {
                let img = img
                    .resize_exact(96, 96, image::imageops::FilterType::Lanczos3)
                    .to_rgba8();
                let color = egui::ColorImage::from_rgba_unmultiplied(
                    [96, 96],
                    img.as_raw(),
                );
                cc.egui_ctx.load_texture("siril-logo", color, egui::TextureOptions::default())
            });

        let app = Self {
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
            viewer_texture: None,
            viewer_info: String::new(),
            viewer_params,
            viewer_format: ExportFormat::Png,
            logo,
            result_info: String::new(),
            error: None,
            notice: None,
            update_repo_text,
            update_status: String::new(),
            update_result: None,
            update_rx: None,
            update_manual: false,
            siril_available,
            series_scan: None,
            auto_running: false,
            auto_index: 0,
        };

        let mut app = app;
        if app.settings.auto_update && !app.settings.update_repo.trim().is_empty() {
            app.check_update_auto();
        }
        app
    }

    fn siril_status(&self) -> (Color32, &'static str) {
        let t = strings(self.settings.language);
        if self.settings.demo_mode {
            return (theme::SUCCESS, t.status_demo);
        }
        if self.siril_available {
            (theme::SUCCESS, t.status_ready)
        } else {
            (theme::DANGER, t.status_missing)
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
            self.notice = Some(strings(self.settings.language).notice_busy.to_string());
            return;
        }

        let id = StepId::ALL[self.current_step];
        let commands = commands_for(id, &project, &self.settings);
        let script = build_script(&commands);
        self.script = script.clone();
        self.log.clear();
        self.error = None;

        if self.settings.demo_mode {
            let t = strings(self.settings.language);
            self.log.push_str(t.demo_log_start);
            self.log.push('\n');
            for command in &commands {
                self.log.push_str(&format!("> {command}\n"));
            }
            self.log.push_str(t.demo_log_done);
            self.log.push('\n');
            self.statuses[self.current_step] = StepStatus::Done;
            self.notice = Some(t.notice_demo_done.to_string());
            self.persist();
            if self.auto_running {
                self.advance_auto();
            }
            return;
        }

        match self.resolved_siril().and_then(|exe| {
            runner::start(&exe, &project.root, &script, id)
        }) {
            Ok(job) => {
                let t = strings(self.settings.language);
                self.log.push_str(&fill(
                    t.log_starting,
                    &all_steps(self.settings.language)[self.current_step].title.to_string(),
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
                self.error = Some(strings(self.settings.language).error_failed.to_string());
                self.auto_running = false;
            } else {
                let t = strings(self.settings.language);
                self.notice = Some(fill(
                    t.notice_step_done,
                    &all_steps(self.settings.language)[idx].title.to_string(),
                ));
                if idx == StepId::Stack.index() || idx == StepId::Finish.index() {
                    self.result_texture = None;
                    self.result_info.clear();
                }
            }
            self.persist();
            if self.auto_running && success {
                self.advance_auto();
            }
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
        match fits::load_preview_with(&path, 1400, self.viewer_params) {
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

    fn result_path(&self) -> Option<std::path::PathBuf> {
        let project = self.project.as_ref()?;
        let mut path = project.root.join("process/result.fit");
        if !path.is_file() {
            path = project.root.join("process/result.fits");
        }
        Some(path)
    }

    fn refresh_viewer_texture(&mut self, ctx: &egui::Context) {
        let Some(path) = self.result_path() else {
            return;
        };
        match fits::load_preview_with(&path, 2400, self.viewer_params) {
            Ok((image, info)) => {
                self.viewer_texture = Some(ctx.load_texture(
                    "siril-ergebnis-vollbild",
                    image,
                    egui::TextureOptions::default(),
                ));
                self.viewer_info = info;
                self.error = None;
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    /// Lädt das Ergebnis in höherer Auflösung und öffnet die Vollbildansicht.
    fn open_viewer(&mut self, ctx: &egui::Context) {
        self.refresh_viewer_texture(ctx);
        if self.viewer_texture.is_some() {
            self.screen = Screen::ResultViewer;
        }
    }

    /// Speichert die aktuelle Vorschau als PNG im Downloads-Ordner.
    fn save_result(&mut self) {
        let Some(path) = self.result_path() else {
            return;
        };
        let format = self.viewer_format;
        let extension = match format {
            ExportFormat::Png => "png",
            ExportFormat::Jpg => "jpg",
            ExportFormat::Tiff16 => "tif",
        };
        let folder = home_dir().join("Downloads");
        if let Err(e) = std::fs::create_dir_all(&folder) {
            self.error = Some(e.to_string());
            return;
        }
        let name = format!(
            "{}_final.{}",
            self.project.as_ref().unwrap().safe_name(),
            extension
        );
        let target = folder.join(name);

        let result = if format == ExportFormat::Tiff16 {
            fits::save_tiff16(&path, &target, 2400, self.viewer_params)
        } else {
            let (preview, _) = match fits::load_preview_with(&path, 2400, self.viewer_params) {
                Ok(value) => value,
                Err(e) => {
                    self.error = Some(e.to_string());
                    return;
                }
            };
            let mut pixels = Vec::with_capacity(preview.pixels.len() * 4);
            for pixel in &preview.pixels {
                pixels.extend_from_slice(&[pixel.r(), pixel.g(), pixel.b(), pixel.a()]);
            }
            let Some(rgba) = image::RgbaImage::from_raw(
                preview.width() as u32,
                preview.height() as u32,
                pixels,
            ) else {
                self.error = Some("Bild konnte nicht erzeugt werden.".to_string());
                return;
            };
            let dynamic = if format == ExportFormat::Jpg {
                image::DynamicImage::ImageRgb8(image::DynamicImage::ImageRgba8(rgba).to_rgb8())
            } else {
                image::DynamicImage::ImageRgba8(rgba)
            };
            dynamic.save(&target).map_err(|e| anyhow::anyhow!(e.to_string()))
        };

        match result {
            Ok(()) => {
                let t = strings(self.settings.language);
                self.notice = Some(fill(t.viewer_saved, &target.display().to_string()));
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    fn result_viewer(&mut self, ctx: &egui::Context) {
        let t = strings(self.settings.language);
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(t.viewer_title).strong().size(18.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(theme::secondary_button(t.close_btn)).clicked() {
                        self.screen = Screen::Wizard;
                    }
                    egui::ComboBox::from_label(t.viewer_format_label)
                        .selected_text(self.viewer_format.label())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.viewer_format,
                                ExportFormat::Png,
                                "PNG",
                            );
                            ui.selectable_value(
                                &mut self.viewer_format,
                                ExportFormat::Jpg,
                                "JPEG",
                            );
                            ui.selectable_value(
                                &mut self.viewer_format,
                                ExportFormat::Tiff16,
                                "TIFF (16-Bit)",
                            );
                        });
                    if ui.add(theme::secondary_button(t.viewer_download)).clicked() {
                        self.save_result();
                    }
                    if ui.add(theme::secondary_button(t.viewer_reset)).clicked() {
                        self.viewer_params = Stretch::default();
                        self.settings.stretch_params = self.viewer_params;
                        self.persist();
                        self.refresh_viewer_texture(ctx);
                    }
                });
            });
            ui.label(
                egui::RichText::new(&self.viewer_info)
                    .size(11.0)
                    .color(theme::MUTED),
            );
            ui.separator();

            let mut reload = false;
            theme::card(ui, |ui| {
                ui.horizontal(|ui| {
                    theme::section_title(ui, "🎛", t.viewer_params);
                    ui.label(
                        egui::RichText::new("Hintergrund abziehen · gemeinsame Skala · Gamma · Sättigung · RGB")
                            .size(10.0)
                            .color(theme::MUTED),
                    );
                });
                ui.columns(7, |columns| {
                    let specs: [(f32, f32, f32, &str); 7] = [
                        (0.0, 0.40, self.viewer_params.background, t.viewer_background),
                        (0.70, 1.0, self.viewer_params.highlight, t.viewer_highlight),
                        (0.5, 3.0, self.viewer_params.gamma, t.viewer_gamma),
                        (0.0, 2.0, self.viewer_params.saturation, t.viewer_saturation),
                        (0.0, 2.0, self.viewer_params.channel_gains[0], t.viewer_red),
                        (0.0, 2.0, self.viewer_params.channel_gains[1], t.viewer_green),
                        (0.0, 2.0, self.viewer_params.channel_gains[2], t.viewer_blue),
                    ];
                    for (index, (min, max, value, label)) in specs.iter().enumerate() {
                        let mut current = *value;
                        let response = columns[index].add(
                            egui::Slider::new(&mut current, *min..=*max)
                                .text(*label)
                                .show_value(true),
                        );
                        if response.drag_stopped() {
                            match index {
                                0 => self.viewer_params.background = current,
                                1 => self.viewer_params.highlight = current,
                                2 => self.viewer_params.gamma = current,
                                3 => self.viewer_params.saturation = current,
                                n => self.viewer_params.channel_gains[n - 4] = current,
                            }
                            reload = true;
                        }
                    }
                });
            });
            if reload {
                self.settings.stretch_params = self.viewer_params;
                self.persist();
                self.refresh_viewer_texture(ctx);
            }

            if let Some(texture) = &self.viewer_texture {
                let available = ui.available_size();
                let size = texture.size_vec2();
                let scale = (available.x / size.x).min(available.y / size.y);
                ui.centered_and_justified(|ui| {
                    ui.add(
                        egui::Image::new((texture.id(), size * scale))
                            .maintain_aspect_ratio(true),
                    );
                });
            } else {
                ui.centered_and_justified(|ui| {
                    ui.colored_label(theme::WARNING, t.viewer_empty);
                });
            }
            self.show_messages(ui);
        });
    }

    fn start_auto_run(&mut self) {
        if self.auto_running || self.job.is_some() {
            return;
        }
        self.auto_running = true;
        self.auto_index = 0;
        self.current_step = 0;
        self.statuses = vec![StepStatus::Todo; 8];
        self.result_texture = None;
        self.result_info.clear();
        self.error = None;
        self.notice = Some(strings(self.settings.language).auto_running.to_string());
        self.run_current_step();
    }

    fn stop_auto_run(&mut self) {
        self.auto_running = false;
        self.job = None;
        if self.statuses[self.current_step] == StepStatus::Running {
            self.statuses[self.current_step] = StepStatus::Todo;
        }
    }

    fn advance_auto(&mut self) {
        if !self.auto_running {
            return;
        }
        self.auto_index += 1;
        if self.auto_index >= 8 {
            self.auto_running = false;
            self.notice = Some(strings(self.settings.language).auto_done.to_string());
            return;
        }
        self.current_step = self.auto_index;
        self.notice = Some(strings(self.settings.language).auto_running.to_string());
        self.run_current_step();
    }

    fn check_update_auto(&mut self) {
        self.update_manual = false;
        self.check_update();
    }

    fn check_update(&mut self) {
        if self.update_rx.is_some() {
            return;
        }
        self.update_manual = true;
        self.update_result = None;
        self.update_status = strings(self.settings.language)
            .update_checking
            .to_string();
        let repo = self.update_repo_text.clone();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let result = match update::check(&repo) {
                Ok(Some(info)) => UpdateResult::Found(info),
                Ok(None) => UpdateResult::UpToDate,
                Err(e) => UpdateResult::Error(e.to_string()),
            };
            let _ = tx.send(result);
        });
        self.update_rx = Some(rx);
    }

    fn install_update(&mut self) {
        let Some(info) = self.update_result.clone() else {
            return;
        };
        self.update_status = strings(self.settings.language)
            .update_installing
            .to_string();
        match update::download(&info).and_then(|path| update::install(&path)) {
            Ok(()) => {
                // Der Helper startet die neue Version automatisch.
                std::process::exit(0);
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    fn poll_update(&mut self, ctx: &egui::Context) {
        let message = self
            .update_rx
            .as_ref()
            .map(|rx| rx.try_recv());

        match message {
            Some(Ok(result)) => {
                self.update_rx = None;
                let t = strings(self.settings.language);
                match result {
                    UpdateResult::Found(info) => {
                        self.update_status = fill(t.update_available, &info.version);
                        self.update_result = Some(info);
                    }
                    UpdateResult::UpToDate => {
                        self.update_status = t.update_none.to_string();
                        self.update_result = None;
                    }
                    UpdateResult::Error(e) => {
                        self.update_status.clear();
                        // Beim automatischen Check still scheitern (z. B. offline).
                        if self.update_manual {
                            self.error = Some(e);
                        }
                        self.update_result = None;
                    }
                }
            }
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                self.update_rx = None;
            }
            None | Some(Err(std::sync::mpsc::TryRecvError::Empty)) => {}
        }
        if self.update_rx.is_some() {
            ctx.request_repaint();
        }
    }

    fn top_bar(&mut self, ctx: &egui::Context) {
        let logo_id = self.logo.as_ref().map(|texture| texture.id());
        let fill = if self.settings.dark_mode {
            Color32::from_rgb(21, 26, 37)
        } else {
            Color32::from_rgb(250, 251, 255)
        };
        egui::TopBottomPanel::top("top_bar")
            .frame(
                egui::Frame::none()
                    .fill(fill)
                    .inner_margin(egui::Margin::symmetric(18.0, 10.0)),
            )
            .show(ctx, |ui| {
                let t = strings(self.settings.language);
                ui.horizontal(|ui| {
                    if let Some(id) = logo_id {
                        ui.add(egui::Image::new((id, egui::vec2(22.0, 22.0))));
                    }
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new("Siril Guide").strong().size(17.0));
                        ui.label(
                            egui::RichText::new(t.app_subtitle)
                                .size(10.0)
                                .color(theme::MUTED),
                        );
                    });
                    ui.add_space(12.0);
                    if let Some(p) = &self.project {
                        let name = p.safe_name();
                        theme::pill(ui, &name, theme::ACCENT);
                    }
                    let (color, text) = self.siril_status();
                    theme::pill(ui, text, color);

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(theme::secondary_button(t.install_btn)).clicked() {
                            self.screen = Screen::InstallGuide;
                            self.error = None;
                        }
                        // Sprache wechseln (DE <-> EN)
                        let next_lang = self.settings.language.other().label();
                        if ui.add(theme::secondary_button(next_lang)).clicked() {
                            self.settings.language = self.settings.language.other();
                            self.persist();
                        }
                        // Dark-Mode explizit mit Text, nicht nur Icon
                        let theme_label = if self.settings.dark_mode {
                            t.theme_light
                        } else {
                            t.theme_dark
                        };
                        if ui.add(theme::secondary_button(theme_label)).clicked() {
                            self.settings.dark_mode = !self.settings.dark_mode;
                            theme::apply(ctx, self.settings.dark_mode);
                            self.persist();
                        }
                        if ui.add(theme::secondary_button(t.settings_btn)).clicked() {
                            self.screen = Screen::NewProject;
                            self.error = None;
                        }
                        if self.project.is_some()
                            && ui.add(theme::secondary_button(t.home_btn)).clicked()
                        {
                            self.screen = Screen::Welcome;
                        }
                        if ui.checkbox(&mut self.settings.demo_mode, t.demo_label).changed() {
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
            .exact_width(252.0)
            .show(ctx, |ui| {
                let t = strings(self.settings.language);
                ui.add_space(6.0);
                ui.label(egui::RichText::new(t.workflow_title).strong().size(11.0).color(theme::MUTED));
                ui.add_space(6.0);
                for (i, def) in all_steps(self.settings.language).iter().enumerate() {
                    let status = self.statuses[i];
                    let selected = self.current_step == i;
                    let color = match status {
                        StepStatus::Todo => theme::MUTED,
                        StepStatus::Running => theme::ACCENT,
                        StepStatus::Done => theme::SUCCESS,
                        StepStatus::Failed => theme::DANGER,
                        StepStatus::Skipped => theme::WARNING,
                    };
                    ui.horizontal(|ui| {
                        theme::step_circle(ui, i + 1, color);
                        let text = egui::RichText::new(def.title)
                            .size(13.0)
                            .color(if selected { theme::ACCENT } else { ui.visuals().text_color() });
                        let button = ui.add(
                            egui::Button::new(text)
                                .frame(false)
                                .min_size(egui::vec2(180.0, 30.0)),
                        );
                        if button.clicked() {
                            self.current_step = i;
                            self.error = None;
                        }
                        ui.label(egui::RichText::new(status.icon()).size(11.0));
                    });
                }
                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);
                let done = self.done_count();
                ui.add(
                    egui::ProgressBar::new(done as f32 / 8.0)
                        .fill(theme::ACCENT)
                        .text(format!("{done}/8 Schritte erledigt")),
                );
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new(t.click_step_hint)
                        .size(11.0)
                        .color(theme::MUTED),
                );
            });
    }

    fn log_panel(&mut self, ctx: &egui::Context) {
        if self.screen != Screen::Wizard {
            return;
        }
        egui::TopBottomPanel::bottom("log").resizable(true).show(ctx, |ui| {
            let t = strings(self.settings.language);
            ui.horizontal(|ui| {
                theme::section_title(ui, "⌨", t.log_title);
                if self.job.is_some() {
                    ui.spinner();
                    ui.label(egui::RichText::new(t.running_label).color(theme::CYAN));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(theme::secondary_button(t.clear_btn)).clicked() {
                        self.log.clear();
                    }
                });
            });
            egui::ScrollArea::vertical()
                .stick_to_bottom(true)
                .max_height(160.0)
                .show(ui, |ui| {
                    // Log absichtlich selectable, damit man es kopieren kann.
                    ui.add(egui::Label::new(&self.log).selectable(true));
                });
        });
    }

    fn welcome_screen(&mut self, ctx: &egui::Context) {
        let logo_id = self.logo.as_ref().map(|texture| texture.id());
        egui::CentralPanel::default().show(ctx, |ui| {
            let t = strings(self.settings.language);

            ui.vertical_centered(|ui| {
                ui.add_space(16.0);
                if let Some(id) = logo_id {
                    ui.add(egui::Image::new((id, egui::vec2(88.0, 88.0))));
                    ui.add_space(10.0);
                }
                ui.label(
                    egui::RichText::new(t.eyebrow)
                        .size(12.0)
                        .color(theme::CYAN),
                );
                ui.add_space(4.0);
                ui.label(egui::RichText::new(t.welcome_title).size(30.0).strong());
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(t.welcome_subtitle)
                        .size(14.0)
                        .color(theme::MUTED),
                );
                ui.add_space(20.0);
            });

            theme::card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("🌌").size(34.0));
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new(t.expect_title).strong().size(16.0),
                        );
                        ui.label(t.expect_body);
                    });
                });
            });

            ui.add_space(18.0);
            ui.horizontal(|ui| {
                let (new, cont) = welcome_cards(ui, &t);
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
                        self.error = Some(t.no_project.to_string());
                    }
                }
            });

            ui.add_space(18.0);
            theme::card(ui, |ui| {
                ui.horizontal(|ui| {
                    theme::pill(ui, t.tip_label, theme::WARNING);
                    ui.label(t.tip_body);
                });
                ui.add_space(8.0);
                ui.label(egui::RichText::new(t.install_card_body).size(12.0).color(theme::MUTED));
                if ui
                    .add(theme::secondary_button(t.install_card_title))
                    .clicked()
                {
                    self.screen = Screen::InstallGuide;
                    self.error = None;
                }
            });
            self.show_messages(ui);
        });
    }

    fn new_project_screen(&mut self, ctx: &egui::Context) {
        let t = strings(self.settings.language);
        if self.picker_open {
            if let Some(picker) = self.picker.as_mut() {
                if let Some(path) = picker.show(ctx, t.folder_picker_title, &mut self.picker_open) {
                    self.root_text = path.display().to_string();
                }
            }
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("🛰").size(26.0));
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new(t.new_project_title).strong().size(21.0));
                    ui.label(
                        egui::RichText::new(t.new_project_subtitle)
                            .color(theme::MUTED),
                    );
                });
            });
            ui.add_space(12.0);

            theme::card(ui, |ui| {
            egui::Grid::new("project_grid")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    ui.label(t.folder_label);
                    ui.horizontal(|ui| {
                        ui.text_edit_singleline(&mut self.root_text);
                        if ui.add(theme::secondary_button(t.choose_btn)).clicked() {
                            let start = std::path::PathBuf::from(&self.root_text);
                            let start = if start.is_dir() { start } else { home_dir() };
                            self.picker = Some(FolderPicker::new(start, self.settings.language));
                            self.picker_open = true;
                        }
                    });
                    ui.end_row();

                    ui.label(t.camera_label);
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut self.camera, CameraKind::Osc, CameraKind::Osc.label(self.settings.language));
                        ui.radio_value(&mut self.camera, CameraKind::Mono, CameraKind::Mono.label(self.settings.language));
                    });
                    ui.end_row();

                    ui.label(t.target_label);
                    ui.text_edit_singleline(&mut self.target);
                    ui.end_row();

                    ui.label(t.cli_label);
                    ui.horizontal(|ui| {
                        if ui.text_edit_singleline(&mut self.siril_text).changed() {
                            self.settings.siril_cli = if self.siril_text.trim().is_empty() {
                                None
                            } else {
                                Some(std::path::PathBuf::from(self.siril_text.trim()))
                            };
                            self.siril_available = detect::find_siril_cli(
                                self.settings.siril_cli.as_deref(),
                            )
                            .is_ok();
                            self.persist();
                        }
                        if ui.add(theme::secondary_button(t.search_btn)).clicked() {
                            match detect::find_siril_cli(None) {
                                Ok(p) => {
                                    self.siril_text = p.display().to_string();
                                    self.settings.siril_cli = Some(p);
                                    self.siril_available = true;
                                    self.persist();
                                }
                                Err(e) => self.error = Some(e.to_string()),
                            }
                        }
                    });
                    ui.end_row();

                    ui.label(t.rejection_label);
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut self.settings.reject_low).speed(0.1));
                        ui.label(t.lower_label);
                        ui.add(egui::DragValue::new(&mut self.settings.reject_high).speed(0.1));
                        ui.label(t.upper_label);
                    });
                    ui.end_row();

                    ui.label(t.options_label);
                    ui.horizontal(|ui| {
                        if ui.checkbox(&mut self.settings.flip, t.flip_label).changed() {
                            self.persist();
                        }
                        if ui
                            .checkbox(&mut self.settings.stretch, t.stretch_label)
                            .changed()
                        {
                            self.persist();
                        }
                        if ui
                            .checkbox(&mut self.settings.denoise, t.denoise_label)
                            .changed()
                        {
                            self.persist();
                        }
                    });
                    ui.end_row();
                });
            });

            // Nur neu scannen, wenn sich der Pfad geändert hat.
            if self
                .series_scan
                .as_ref()
                .map(|scan| scan.root != self.root_text)
                .unwrap_or(true)
            {
                self.series_scan = Some(scan_series(&self.root_text));
            }
            let scan = self.series_scan.clone().unwrap();

            ui.add_space(14.0);
            theme::section_title(ui, "📷", t.found_title);
            let series = [
                ("Bias", scan.bias.clone()),
                ("Flat", scan.flat.clone()),
                ("Dark", scan.dark.clone()),
                ("Light", Some(scan.light.clone())),
            ];
            for (name, entry) in series {
                let (dir, count) = entry.unwrap_or_else(|| ("-".to_string(), 0));
                ui.horizontal(|ui| {
                    let color = if count > 0 {
                        theme::SUCCESS
                    } else {
                        theme::WARNING
                    };
                    theme::pill(ui, &format!("{name}: {count}"), color);
                    ui.label(
                        egui::RichText::new(dir)
                            .size(11.0)
                            .color(theme::MUTED),
                    );
                });
            }
            ui.label(
                egui::RichText::new(t.missing_note)
                    .size(11.0)
                    .color(theme::MUTED),
            );

            ui.add_space(14.0);
            theme::card(ui, |ui| {
                theme::section_title(ui, "⬆", t.update_title);
                ui.horizontal(|ui| {
                    ui.label(t.update_repo_label);
                    if ui.text_edit_singleline(&mut self.update_repo_text).changed() {
                        self.settings.update_repo = self.update_repo_text.clone();
                        self.persist();
                    }
                });
                ui.label(
                    egui::RichText::new(t.update_hint)
                        .size(11.0)
                        .color(theme::MUTED),
                );
                ui.add_space(6.0);
                if ui
                    .checkbox(&mut self.settings.auto_update, t.auto_update_label)
                    .changed()
                {
                    self.persist();
                }
                ui.horizontal(|ui| {
                    if ui.add(theme::secondary_button(t.update_check_btn)).clicked() {
                        self.check_update();
                    }
                    if self.update_result.is_some()
                        && ui.add(theme::primary_button(t.update_install_btn)).clicked()
                    {
                        self.install_update();
                    }
                });
                if !self.update_status.is_empty() {
                    ui.add_space(4.0);
                    ui.label(&self.update_status);
                }
            });

            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if ui.add(theme::secondary_button(t.back_btn)).clicked() {
                    self.screen = Screen::Welcome;
                }
                if ui.add(theme::primary_button(t.start_btn)).clicked() {
                    let root = std::path::PathBuf::from(&self.root_text);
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
        let steps = all_steps(self.settings.language);
        let def = &steps[self.current_step];
        let id = def.id;

        egui::CentralPanel::default().show(ctx, |ui| {
            let t = strings(self.settings.language);
            egui::ScrollArea::vertical().show(ui, |ui| {
            theme::card(ui, |ui| {
                ui.horizontal(|ui| {
                    theme::pill(
                        ui,
                        &fill(t.step_label, &(self.current_step + 1).to_string()),
                        theme::ACCENT,
                    );
                    ui.label(egui::RichText::new(def.title).strong().size(20.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        theme::pill(
                            ui,
                            &fill(t.frames_label, &(project.light_count).to_string()),
                            theme::CYAN,
                        );
                    });
                });
                ui.add_space(6.0);
                ui.label(def.purpose);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if self.auto_running {
                        if ui.add(theme::secondary_button(t.auto_stop)).clicked() {
                            self.stop_auto_run();
                        }
                        ui.label(egui::RichText::new(t.auto_running).color(theme::ACCENT));
                        ui.spinner();
                    } else if ui.add(theme::primary_button(t.auto_run_btn)).clicked() {
                        self.start_auto_run();
                    }
                });
            });

            ui.add_space(10.0);
            theme::card(ui, |ui| {
                ui.collapsing(t.why_title, |ui| {
                    ui.label(def.why);
                });
                ui.collapsing(t.needs_title, |ui| {
                    ui.label(def.needs);
                });
                ui.collapsing(t.tip_title, |ui| {
                    ui.label(def.tip);
                });
            });

            let missing = project.missing_series();
            if !missing.is_empty() && self.current_step < StepId::Calibrate.index() {
                ui.colored_label(
                    theme::WARNING,
                    fill(t.missing_text, &(missing.join(", ").to_string())),
                );
            }

            ui.add_space(10.0);
            theme::section_title(ui, "⌘", t.commands_title);
            if self.script.is_empty() {
                self.script = build_script(&commands_for(id, &project, &self.settings));
            }
            theme::card_with_fill(ui, Some(ui.visuals().code_bg_color), |ui| {
                egui::ScrollArea::vertical()
                    .max_height(120.0)
                    .show(ui, |ui| ui.monospace(&self.script));
            });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let busy = self.job.is_some() || self.auto_running;
                let run = ui.add_enabled(!busy, theme::secondary_button(t.run_btn));
                if run.clicked() {
                    self.run_current_step();
                }
                let skip_label = if project.is_optional(id) {
                    t.skip_optional
                } else {
                    t.skip_btn
                };
                if ui.add(theme::secondary_button(skip_label)).clicked() {
                    self.skip_current_step();
                }
                if self.current_step > 0
                    && ui.add(theme::secondary_button(t.back_btn)).clicked()
                {
                    self.current_step -= 1;
                    self.error = None;
                }
                if self.current_step + 1 < 8
                    && ui.add(theme::secondary_button(t.next_btn)).clicked()
                {
                    self.current_step += 1;
                    self.error = None;
                }
            });

            if id == StepId::Stack || id == StepId::Finish {
                ui.add_space(12.0);
                theme::card(ui, |ui| {
                    theme::section_title(ui, "🖼", t.result_title);
                    if self.statuses[StepId::Stack.index()] != StepStatus::Done {
                        ui.label(t.result_wait);
                    } else if let Some(texture) = &self.result_texture {
                        ui.label(&self.result_info);
                        ui.add(
                            egui::Image::new((texture.id(), texture.size_vec2())).max_size(
                                egui::vec2(ui.available_width(), 420.0),
                            ),
                        );
                    } else {
                        if ui.add(theme::secondary_button(t.show_result_btn)).clicked() {
                            self.load_result(ctx);
                        }
                        if !self.result_info.is_empty() {
                            ui.colored_label(theme::DANGER, &self.result_info);
                        }
                    }
                    if self.statuses[StepId::Stack.index()] == StepStatus::Done {
                        ui.add_space(6.0);
                        if ui.add(theme::secondary_button(t.viewer_open_btn)).clicked() {
                            self.open_viewer(ctx);
                        }
                    }
                    let out = project.root.join(format!("{}_final.fit", project.safe_name()));
                    ui.label(
                        egui::RichText::new(fill(t.saved_as, &(out.display().to_string())))
                            .size(11.0)
                            .color(theme::MUTED),
                    );
                });
            }

            self.show_messages(ui);
            });
        });
    }

    fn install_guide_screen(&mut self, ctx: &egui::Context) {
        let t = strings(self.settings.language);
        let os = std::env::consts::OS;
        let os_name = match os {
            "linux" => t.os_linux,
            "windows" => t.os_windows,
            "macos" => t.os_macos,
            other => other,
        };

        let link = |ui: &mut egui::Ui, label: &str, url: &str| {
            if ui.add(egui::Link::new(label)).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
            }
            ui.label(egui::RichText::new(url).size(10.0).color(theme::MUTED));
        };

        egui::CentralPanel::default().show(ctx, |ui| {
            theme::card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("🌐").size(28.0));
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(t.install_title).strong().size(21.0));
                        ui.label(egui::RichText::new(t.install_subtitle).color(theme::MUTED));
                    });
                });
                ui.add_space(8.0);
                theme::pill(ui, &fill(t.os_detected, &(os_name).to_string()), theme::ACCENT);
            });

            ui.add_space(14.0);

            match os {
                "linux" => {
                    theme::card(ui, |ui| {
                        theme::section_title(ui, "🐧", t.linux_packages);
                        ui.monospace("sudo apt install siril     # Debian / Ubuntu");
                        ui.monospace("sudo dnf install siril     # Fedora");
                        ui.monospace("sudo pacman -S siril       # Arch");
                        ui.add_space(10.0);
                        theme::section_title(ui, "📦", t.linux_appimage);
                        link(ui, t.open_link, "https://free-astro.org/download/Siril-1.4.5-x86_64.AppImage");
                        ui.add_space(8.0);
                        theme::section_title(ui, "🧩", t.linux_flatpak);
                        ui.monospace("flatpak install flathub org.free_astro.siril");
                    });
                }
                "windows" => {
                    theme::card(ui, |ui| {
                        theme::section_title(ui, "🪟", t.windows_setup);
                        link(ui, t.open_link, "https://free-astro.org/download/siril-1.4.5-ucrt64-setup.exe");
                        ui.add_space(10.0);
                        theme::section_title(ui, "📦", t.windows_portable);
                        link(ui, t.open_link, "https://free-astro.org/download/siril-1.4.5-ucrt64_win.zip");
                    });
                }
                "macos" => {
                    theme::card(ui, |ui| {
                        theme::section_title(ui, "🍎", t.macos_intel);
                        link(ui, t.open_link, "https://free-astro.org/download/siril-1.4.5-x86_64.dmg");
                        ui.add_space(10.0);
                        theme::section_title(ui, "🍏", t.macos_apple);
                        link(ui, t.open_link, "https://free-astro.org/download/siril-1.4.5-arm64.dmg");
                    });
                }
                _ => {
                    theme::card(ui, |ui| {
                        link(ui, t.open_link, "https://siril.org/download/");
                    });
                }
            }

            ui.add_space(16.0);
            ui.horizontal(|ui| {
                if ui.add(theme::secondary_button(t.back_btn)).clicked() {
                    self.screen = Screen::Welcome;
                }
                if ui.add(theme::secondary_button(t.set_path_btn)).clicked() {
                    self.screen = Screen::NewProject;
                }
            });
            self.show_messages(ui);
        });
    }

    fn show_messages(&mut self, ui: &mut egui::Ui) {
        let t = strings(self.settings.language);

        if let Some(info) = self.update_result.clone() {
            ui.add_space(8.0);
            let fill_color = theme::soft_fill(ui);
            theme::card_with_fill(ui, Some(fill_color), |ui| {
                ui.horizontal(|ui| {
                    theme::pill(ui, "UPDATE", theme::ACCENT);
                    ui.label(fill(t.update_available, &info.version));
                });
                ui.horizontal(|ui| {
                    if ui.add(theme::primary_button(t.update_now_btn)).clicked() {
                        self.install_update();
                    }
                    if ui.add(theme::secondary_button(t.update_later_btn)).clicked() {
                        self.update_result = None;
                        self.update_status.clear();
                    }
                });
            });
        }

        let error = self.error.clone();
        if let Some(err) = error {
            ui.add_space(8.0);
            let danger = theme::danger_fill(ui);
            theme::card_with_fill(ui, Some(danger), |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("⚠").color(theme::DANGER));
                    ui.colored_label(theme::DANGER, &err);
                });
            });
            if ui.add(theme::secondary_button(t.close_btn)).clicked() {
                self.error = None;
            }
        }
        let notice = self.notice.clone();
        if let Some(text) = notice {
            ui.add_space(8.0);
            let success = theme::success_fill(ui);
            theme::card_with_fill(ui, Some(success), |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("✦").color(theme::SUCCESS));
                    ui.colored_label(theme::SUCCESS, &text);
                });
            });
            if ui.add(theme::secondary_button(t.ok_btn)).clicked() {
                self.notice = None;
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_job(ctx);
        self.poll_update(ctx);
        if self.screen == Screen::ResultViewer {
            self.result_viewer(ctx);
            return;
        }
        self.top_bar(ctx);
        self.side_panel(ctx);
        self.log_panel(ctx);
        match self.screen {
            Screen::Welcome => self.welcome_screen(ctx),
            Screen::NewProject => self.new_project_screen(ctx),
            Screen::Wizard => self.wizard_screen(ctx),
            Screen::InstallGuide => self.install_guide_screen(ctx),
            Screen::ResultViewer => self.result_viewer(ctx),
        }

    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Language;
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

    #[test]
    fn de_und_en_sind_verschieden() {
        assert_ne!(
            strings(Language::De).welcome_title,
            strings(Language::En).welcome_title
        );
        assert_ne!(
            all_steps(Language::De)[0].title,
            all_steps(Language::En)[0].title
        );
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
                let (new, cont) = welcome_cards(ui, &strings(crate::i18n::Language::De));
                *c1.lock().unwrap() = Some((new.rect, cont.rect));
            });
        });

        let (new_rect, _) = captured.lock().unwrap().unwrap();
        let center = new_rect.center();

        let clicked = Arc::new(Mutex::new(false));
        let c2 = clicked.clone();
        let _ = ctx.run(input_with_click(Some(center)), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let (new, _) = welcome_cards(ui, &strings(crate::i18n::Language::De));
                *c2.lock().unwrap() = new.clicked();
            });
        });

        assert!(
            *clicked.lock().unwrap(),
            "Der Button 'Neues Projekt' muss anklickbar sein"
        );
    }
}
