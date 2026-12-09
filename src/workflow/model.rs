use crate::fits::Stretch;
use crate::fits;
use crate::i18n::Language;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CameraKind {
    #[default]
    Osc,
    Mono,
}

impl CameraKind {
    pub fn label(self, lang: Language) -> &'static str {
        match (self, lang) {
            (CameraKind::Osc, Language::De) => "Farbkamera (OSC / Bayer)",
            (CameraKind::Mono, Language::De) => "Monokamera",
            (CameraKind::Osc, Language::En) => "Color camera (OSC / Bayer)",
            (CameraKind::Mono, Language::En) => "Mono camera",
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum StepId {
    #[default]
    Convert,
    Bias,
    Flat,
    Dark,
    Calibrate,
    Register,
    Stack,
    Finish,
}

impl StepId {
    pub const ALL: [StepId; 8] = [
        StepId::Convert,
        StepId::Bias,
        StepId::Flat,
        StepId::Dark,
        StepId::Calibrate,
        StepId::Register,
        StepId::Stack,
        StepId::Finish,
    ];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|s| *s == self).unwrap()
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum StepStatus {
    #[default]
    Todo,
    Running,
    Done,
    Failed,
    Skipped,
}

impl StepStatus {
    pub fn icon(self) -> &'static str {
        match self {
            StepStatus::Todo => "⬜",
            StepStatus::Running => "⏳",
            StepStatus::Done => "✅",
            StepStatus::Failed => "❌",
            StepStatus::Skipped => "⏭",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    pub root: PathBuf,
    pub camera: CameraKind,
    pub target_name: String,
    pub has_bias: bool,
    pub has_flat: bool,
    pub has_dark: bool,
    pub bias_count: usize,
    pub flat_count: usize,
    pub dark_count: usize,
    pub light_count: usize,
    /// Tatsächlich gefundene Ordner (relative Pfade) – es können auch
    /// `bias/`, `Darks/` oder `DWARF_RAW_.../` sein.
    pub bias_dir: Option<String>,
    pub flat_dir: Option<String>,
    pub dark_dir: Option<String>,
    pub light_dir: String,
}

impl Project {
    /// Erkennt automatisch, welche Bildserien im Projektordner liegen.
    /// Unterstützt `biases/` genauso wie `bias/`, `Darks/` oder `flat/` und
    /// durchsucht Unterordner rekursiv.
    pub fn discover(root: PathBuf, camera: CameraKind, target_name: String) -> Result<Self> {
        if !root.is_dir() {
            anyhow::bail!("Der Ordner existiert nicht: {}", root.display());
        }
        let bias_dir = find_series_dir(&root, &["biases", "bias", "biasframes"]);
        let flat_dir = find_series_dir(&root, &["flats", "flat", "flatframes"]);
        let dark_dir = find_series_dir(&root, &["darks", "dark", "darkframes"]);
        let light_dir = find_light_dir(&root, &[&bias_dir, &flat_dir, &dark_dir]);

        for dir in ["process", "masters"] {
            fs::create_dir_all(root.join(dir))
                .with_context(|| format!("Konnte {} nicht anlegen", dir))?;
        }

        // Alte Sequenzdateien und -symlinks entfernen, damit keine verwaisten
        // Verweise auf frühere Staging-Dateien übrig bleiben.
        if let Ok(entries) = fs::read_dir(root.join("process")) {
            for entry in entries.filter_map(Result::ok) {
                // is_file() folgt Symlinks – verwaiste Verweise würden übersehen.
                if !entry.path().is_dir() {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }

        // Sirils `convert` liest nur das aktuelle Verzeichnis. Wir legen daher
        // flache Staging-Ordner an (Hardlinks, sonst Kopien), damit auch Bilder
        // in cam_0/, cam_1/ usw. gefunden werden.
        let bias_count = stage_series(&root, bias_dir.as_deref(), "bias")?;
        let flat_count = stage_series(&root, flat_dir.as_deref(), "flat")?;
        let dark_count = stage_series(&root, dark_dir.as_deref(), "dark")?;
        let light_count = stage_series(&root, Some(&light_dir), "light")?;

        if light_count == 0 {
            anyhow::bail!(
                "Keine Aufnahmen gefunden. Erwartet werden Bilder in einem Unterordner (z. B. lights/ oder DWARF_RAW_.../)."
            );
        }

        Ok(Self {
            root,
            camera,
            target_name,
            has_bias: bias_count > 0,
            has_flat: flat_count > 0,
            has_dark: dark_count > 0,
            bias_count,
            flat_count,
            dark_count,
            light_count,
            bias_dir,
            flat_dir,
            dark_dir,
            light_dir,
        })
    }

    /// True, wenn ein Schritt für dieses Projekt Übersprungen werden darf.
    pub fn is_optional(&self, id: StepId) -> bool {
        match id {
            StepId::Bias => !self.has_bias,
            StepId::Flat => !self.has_flat,
            StepId::Dark => !self.has_dark,
            _ => false,
        }
    }

    pub fn missing_series(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if !self.has_bias {
            out.push("Bias");
        }
        if !self.has_flat {
            out.push("Flat");
        }
        if !self.has_dark {
            out.push("Dark");
        }
        out
    }

    pub fn safe_name(&self) -> String {
        let name: String = self
            .target_name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        if name.is_empty() {
            "result".to_string()
        } else {
            name
        }
    }

    pub fn save(&self) -> Result<()> {
        let path = self.root.join("siril-guide.json");
        let json = serde_json::to_string_pretty(self)?;
        fs::write(path, json).context("Projektstand konnte nicht gespeichert werden")?;
        Ok(())
    }

    pub fn load(root: &Path) -> Result<Self> {
        let path = root.join("siril-guide.json");
        let json = fs::read_to_string(&path)
            .with_context(|| format!("Kein Projektstand in {}", path.display()))?;
        serde_json::from_str(&json).context("Projektdatei ist beschädigt")
    }
}

/// Sammelt alle Bilddateien rekursiv (bis Tiefe 4).
fn collect_images(dir: &Path, depth: u32) -> Vec<PathBuf> {
    if depth > 4 || !dir.is_dir() {
        return Vec::new();
    }
    let mut found = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if name.contains("thumbnail") || name.contains("thumb") || name.contains("preview") {
                    continue;
                }
                found.extend(collect_images(&path, depth + 1));
            } else if path
                .extension()
                .and_then(|e| e.to_str())
                .map(is_image_extension)
                .unwrap_or(false)
                && !path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.to_ascii_lowercase().starts_with("failed_"))
                    .unwrap_or(false)
            {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

/// Erzeugt einen flachen Ordner `process/<base>_src` mit allen Bildern der Serie.
fn stage_series(root: &Path, source: Option<&str>, base: &str) -> Result<usize> {
    let destination = root.join("process").join(format!("{base}_src"));
    fs::create_dir_all(&destination)?;
    for entry in fs::read_dir(&destination)?.filter_map(Result::ok) {
        if entry.path().is_file() {
            let _ = fs::remove_file(entry.path());
        }
    }
    let Some(source) = source else {
        return Ok(0);
    };
    let mut all_images = collect_images(&root.join(source), 0);
    // Wenn echte FITS-Daten vorhanden sind,ignorieren wir Referenz-/Vorschaubilder
    // anderer Formate (z. B. img_reference.png).
    let is_fits = |path: &Path| {
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| matches!(e.to_ascii_lowercase().as_str(), "fit" | "fits" | "fts"))
            .unwrap_or(false)
    };
    if all_images.iter().any(|p| is_fits(p.as_path())) {
        all_images.retain(|p| is_fits(p.as_path()));
    }

    // Siril kann nur Bilder gleicher Größe stapeln. Wir behalten die größte
    // Gruppe mit identischer Auflösung und verwerfen den Rest.
    let mut groups: std::collections::HashMap<Option<(usize, usize, usize)>, Vec<PathBuf>> =
        std::collections::HashMap::new();
    for image in all_images {
        let size = fits::shape(&image).or_else(|| {
            image::image_dimensions(&image)
                .ok()
                .map(|(w, h)| (w as usize, h as usize, 1))
        });
        groups.entry(size).or_default().push(image);
    }
    let images = groups
        .into_iter()
        .max_by_key(|(size, files)| (files.len(), size.map(|(w, _, _)| w).unwrap_or(0)))
        .map(|(_, files)| files)
        .unwrap_or_default();

    for (index, image) in images.iter().enumerate() {
        let extension = image
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("fit");
        let target = destination.join(format!("img_{:05}.{extension}", index + 1));
        if fs::hard_link(image, &target).is_err() {
            fs::copy(image, &target)?;
        }
    }
    Ok(images.len())
}

/// Sucht einen der bekannten Namen für Bias/Flat/Dark im Projektordner.
pub fn find_series_dir(root: &Path, names: &[&str]) -> Option<String> {
    let entries = fs::read_dir(root).ok()?;
    for entry in entries.filter_map(Result::ok) {
        if !entry.path().is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if names.iter().any(|n| name == *n) {
            return Some(entry.file_name().to_string_lossy().to_string());
        }
    }
    None
}

/// Findet den Ordner mit den Light-Aufnahmen. Bevorzugt Namen mit "light",
/// sonst den Unterordner mit den meisten Bilddateien.
pub fn find_light_dir(root: &Path, excluded: &[&Option<String>]) -> String {
    let Ok(entries) = fs::read_dir(root) else {
        return "lights".to_string();
    };
    let mut best: Option<(String, usize)> = None;
    for entry in entries.filter_map(Result::ok) {
        if !entry.path().is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_ascii_lowercase();
        if excluded.iter().any(|x| x.as_deref() == Some(name.as_str()))
            || lower == "process"
            || lower == "masters"
            || lower.starts_with('.')
        {
            continue;
        }
        let count = count_images(&entry.path());
        if count == 0 {
            continue;
        }
        let preferred = name.to_ascii_lowercase().contains("light");
        let score = count + if preferred { 1_000_000 } else { 0 };
        if best.as_ref().map(|(_, s)| score > *s).unwrap_or(true) {
            best = Some((name, score));
        }
    }
    best.map(|(name, _)| name).unwrap_or_else(|| "lights".to_string())
}

/// Zählt Bilddateien rekursiv (bis Tiefe 4), z. B. auch in `bias/cam_0/`.
pub fn count_images(dir: &Path) -> usize {
    fn walk(dir: &Path, depth: u32) -> usize {
        if depth > 4 || !dir.is_dir() {
            return 0;
        }
        fs::read_dir(dir)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .map(|entry| {
                        let path = entry.path();
                        if path.is_dir() {
                            walk(&path, depth + 1)
                        } else if path
                            .extension()
                            .and_then(|x| x.to_str())
                            .map(is_image_extension)
                            .unwrap_or(false)
                        {
                            1
                        } else {
                            0
                        }
                    })
                    .sum()
            })
            .unwrap_or(0)
    }
    walk(dir, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erkennt_andere_ordnernamen_und_unterordner() {
        let root = std::env::temp_dir().join(format!(
            "siril-guide-projekt-test-{}",
            std::process::id()
        ));
        for dir in ["bias/cam_0", "flat/cam_1", "Darks/tele", "DWARF_RAW_TELE_M 42"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        for (dir, name) in [
            ("bias/cam_0", "b.fit"),
            ("flat/cam_1", "f.fit"),
            ("Darks/tele", "d.fit"),
            ("DWARF_RAW_TELE_M 42", "l.fit"),
        ] {
            fs::write(root.join(dir).join(name), b"dummy").unwrap();
        }

        let project = Project::discover(root.clone(), CameraKind::Osc, "M 42".into()).unwrap();
        assert_eq!(project.bias_dir.as_deref(), Some("bias"));
        assert_eq!(project.flat_dir.as_deref(), Some("flat"));
        assert_eq!(project.dark_dir.as_deref(), Some("Darks"));
        assert_eq!(project.light_dir, "DWARF_RAW_TELE_M 42");
        assert_eq!(project.bias_count, 1);
        assert_eq!(project.light_count, 1);

        fs::remove_dir_all(root).ok();
    }
}

pub fn is_image_extension(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "fit" | "fits" | "fts" | "raw" | "cr2" | "cr3" | "nef" | "arw" | "dng"
            | "tif" | "tiff" | "jpg" | "jpeg" | "png" | "ser" | "bmp" | "ppm" | "pnm"
            | "xisf"
    )
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    pub siril_cli: Option<PathBuf>,
    pub reject_low: u32,
    pub reject_high: u32,
    pub demo_mode: bool,
    pub flip: bool,
    pub stretch: bool,
    #[serde(default = "default_true")]
    pub denoise: bool,
    pub last_project: Option<PathBuf>,
    #[serde(default = "default_dark")]
    pub dark_mode: bool,
    #[serde(default)]
    pub language: Language,
    #[serde(default)]
    pub update_repo: String,
    #[serde(default = "default_true")]
    pub auto_update: bool,
    #[serde(default)]
    pub stretch_params: Stretch,
}

fn default_true() -> bool {
    true
}

fn default_dark() -> bool {
    false
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            siril_cli: None,
            reject_low: 3,
            reject_high: 3,
            demo_mode: false,
            flip: true,
            stretch: true,
            denoise: true,
            last_project: None,
            dark_mode: false,
            language: Language::De,
            update_repo: "trstnjmn/Siril_2.0".to_string(),
            auto_update: true,
            stretch_params: Stretch::default(),
        }
    }
}

impl Settings {
    pub fn config_path() -> PathBuf {
        let base = env::var_os("HOME")
            .or_else(|| env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join(".siril-guide").join("config.json")
    }

    pub fn load() -> Self {
        fs::read_to_string(Self::config_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }
}
