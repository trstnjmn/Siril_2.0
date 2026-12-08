use anyhow::Result;
use std::env;
use std::path::{Path, PathBuf};

/// Sucht siril-cli auf allen drei Plattformen.
/// Reihenfolge: explizit gesetzter Pfad -> PATH -> typische Installationsorte.
pub fn find_siril_cli(explicit: Option<&Path>) -> Result<PathBuf> {
    if let Some(p) = explicit {
        if p.is_file() {
            return Ok(p.to_path_buf());
        }
        anyhow::bail!("Der eingestellte Pfad ist keine Datei: {}", p.display());
    }

    let exe = if cfg!(windows) {
        "siril-cli.exe"
    } else {
        "siril-cli"
    };

    if let Some(paths) = env::var_os("PATH") {
        for dir in env::split_paths(&paths) {
            let candidate = dir.join(exe);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }

    let home = env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from);

    let mut candidates: Vec<PathBuf> = Vec::new();

    #[cfg(target_os = "linux")]
    if let Some(ref h) = home {
        candidates.push(h.join("Applications/Siril.AppDir/usr/bin/siril-cli"));
        candidates.push(h.join(".local/bin/siril-cli"));
    }
    #[cfg(target_os = "linux")]
    candidates.push(PathBuf::from("/usr/bin/siril-cli"));
    #[cfg(target_os = "linux")]
    candidates.push(PathBuf::from("/opt/siril/bin/siril-cli"));

    #[cfg(target_os = "macos")]
    if let Some(ref h) = home {
        candidates.push(h.join("Applications/Siril.App/Contents/MacOS/siril-cli"));
    }
    #[cfg(target_os = "macos")]
    candidates.push(PathBuf::from("/Applications/Siril.app/Contents/MacOS/siril-cli"));
    #[cfg(target_os = "macos")]
    candidates.push(PathBuf::from("/opt/homebrew/bin/siril-cli"));
    #[cfg(target_os = "macos")]
    candidates.push(PathBuf::from("/usr/local/bin/siril-cli"));

    #[cfg(target_os = "windows")]
    {
        if let Some(program_files) = env::var_os("ProgramFiles") {
            candidates.push(PathBuf::from(program_files).join("Siril/siril-cli.exe"));
        }
        if let Some(program_files) = env::var_os("ProgramFiles(x86)") {
            candidates.push(PathBuf::from(program_files).join("Siril/siril-cli.exe"));
        }
        if let Some(ref h) = home {
            candidates.push(h.join("AppData/Local/Programs/Siril/siril-cli.exe"));
        }
    }

    for candidate in candidates {
        if candidate.is_file() {
            return Ok(candidate);
        }
    }

    anyhow::bail!(
        "siril-cli wurde nicht gefunden. Bitte Siril installieren oder den Pfad in den Einstellungen setzen."
    )
}

/// Lesbare Installationshilfe je Plattform.
pub fn install_hint() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "Siril von siril.org herunterladen und installieren. siril-cli liegt dann meist unter C:\\Program Files\\Siril\\siril-cli.exe."
    }
    #[cfg(target_os = "macos")]
    {
        "Siril von siril.org als .app installieren oder `brew install siril` verwenden. Danach siril-cli in den Einstellungen auswählen."
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        "Siril über die Paketverwaltung installieren (z. B. `sudo apt install siril`) oder das AppImage von siril.org nutzen. Danach siril-cli in den Einstellungen auswählen."
    }
}
