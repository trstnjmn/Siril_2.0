use crate::i18n::{strings, Language};
use egui::Window;
use std::fs;
use std::path::{Path, PathBuf};

/// Kleiner ordnerübergreifender Verzeichniswähler – rein mit std, daher auf
/// Linux, Windows und macOS identisch und ohne zusätzliche GTK-/Win32-Abhängigkeit.
pub struct FolderPicker {
    current: PathBuf,
    entries: Vec<PathBuf>,
    error: Option<String>,
    language: Language,
}

impl FolderPicker {
    pub fn new(start: PathBuf, language: Language) -> Self {
        let mut picker = Self {
            current: start,
            entries: Vec::new(),
            error: None,
            language,
        };
        picker.refresh();
        picker
    }

    fn refresh(&mut self) {
        self.entries.clear();
        self.error = None;
        match fs::read_dir(&self.current) {
            Ok(read) => {
                let mut dirs: Vec<PathBuf> = read
                    .filter_map(Result::ok)
                    .filter(|e| e.path().is_dir())
                    .map(|e| e.path())
                    .collect();
                dirs.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
                self.entries = dirs;
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    fn go_up(&mut self) {
        if let Some(parent) = self.current.parent() {
            self.current = parent.to_path_buf();
            self.refresh();
        }
    }

    /// Gibt Some(pfad) zurück, wenn der Nutzer einen Ordner bestätigt hat.
    /// `open` wird auf false gesetzt, sobald das Fenster geschlossen wird.
    pub fn show(&mut self, ctx: &egui::Context, title: &str, open: &mut bool) -> Option<PathBuf> {
        let t = strings(self.language);
        let mut chosen = None;
        let mut close = false;
        let response = Window::new(title)
            .open(open)
            .collapsible(false)
            .resizable(true)
            .default_width(540.0)
            .default_height(460.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button(t.up_btn).clicked() {
                        self.go_up();
                    }
                    ui.label(self.current.display().to_string());
                });
                ui.separator();

                if let Some(err) = &self.error {
                    ui.colored_label(egui::Color32::RED, err);
                }

                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    for entry in self.entries.clone() {
                        let name = entry
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| "?".to_string());
                        if ui.button(format!("📁 {name}")).clicked() {
                            self.current = entry;
                            self.refresh();
                        }
                    }
                    if self.entries.is_empty() && self.error.is_none() {
                        ui.label(t.no_subfolders);
                    }
                });

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button(t.cancel_btn).clicked() {
                        close = true;
                    }
                    if ui.button(t.select_folder_btn).clicked() {
                        chosen = Some(self.current.clone());
                        close = true;
                    }
                });
            });

        if close || response.is_none() {
            *open = false;
        }
        chosen
    }
}

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(".").to_path_buf())
}
