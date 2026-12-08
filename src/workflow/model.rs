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
}

impl Project {
    /// Erkennt automatisch, welche Bildserien im Projektordner liegen.
    pub fn discover(root: PathBuf, camera: CameraKind, target_name: String) -> Result<Self> {
        if !root.is_dir() {
            anyhow::bail!("Der Ordner existiert nicht: {}", root.display());
        }
        let bias_count = count_images(&root.join("biases"));
        let flat_count = count_images(&root.join("flats"));
        let dark_count = count_images(&root.join("darks"));
        let light_count = count_images(&root.join("lights"));

        if light_count == 0 {
            anyhow::bail!(
                "Keine Aufnahmen gefunden. Erwartet werden Bilder im Ordner 'lights'."
            );
        }

        for dir in ["process", "masters"] {
            fs::create_dir_all(root.join(dir))
                .with_context(|| format!("Konnte {} nicht anlegen", dir))?;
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

pub fn count_images(dir: &Path) -> usize {
    if !dir.is_dir() {
        return 0;
    }
    fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter(|e| {
                    e.path().is_file()
                        && e.path()
                            .extension()
                            .and_then(|x| x.to_str())
                            .map(|ext| is_image_extension(ext))
                            .unwrap_or(false)
                })
                .count()
        })
        .unwrap_or(0)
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
    pub last_project: Option<PathBuf>,
    #[serde(default = "default_dark")]
    pub dark_mode: bool,
    #[serde(default)]
    pub language: Language,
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
            last_project: None,
            dark_mode: false,
            language: Language::De,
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
