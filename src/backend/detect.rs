use anyhow::{bail, Result};
#[cfg(unix)]
use anyhow::Context;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn cli_name() -> &'static str {
    if cfg!(windows) {
        "siril-cli.exe"
    } else {
        "siril-cli"
    }
}

fn is_appimage(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("appimage"))
        .unwrap_or(false)
}

fn base_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = env::var_os("HOME").or_else(|| env::var_os("USERPROFILE")) {
        let home = PathBuf::from(home);
        dirs.push(home.join("Applications"));
        dirs.push(home.join("Downloads"));
        dirs.push(home.join("Bilder"));
        dirs.push(home.join("Pictures"));
        dirs.push(home.clone());
    }
    if let Ok(cwd) = env::current_dir() {
        dirs.push(cwd);
    }
    dirs
}

/// Sucht siril-cli auf Linux, Windows und macOS.
/// Ein explizit angegebener AppImage-Pfad wird automatisch extrahiert und
/// über einen Wrapper als siril-cli nutzbar gemacht.
pub fn find_siril_cli(explicit: Option<&Path>) -> Result<PathBuf> {
    if let Some(path) = explicit {
        if is_appimage(path) {
            return prepare_appimage(path);
        }
        if path.is_file() {
            return Ok(path.to_path_buf());
        }
        bail!("Der eingestellte Pfad ist keine Datei: {}", path.display());
    }

    let exe = cli_name();
    if let Some(paths) = env::var_os("PATH") {
        for dir in env::split_paths(&paths) {
            let candidate = dir.join(exe);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }

    let mut candidates: Vec<PathBuf> = Vec::new();

    #[cfg(target_os = "linux")]
    {
        candidates.push(PathBuf::from("/usr/bin/siril-cli"));
        candidates.push(PathBuf::from("/opt/siril/bin/siril-cli"));
        if let Some(home) = env::var_os("HOME") {
            let home = PathBuf::from(home);
            candidates.push(home.join("Applications/Siril.AppDir/usr/bin/siril-cli"));
            candidates.push(home.join(".local/bin/siril-cli"));
        }
    }

    #[cfg(target_os = "macos")]
    {
        candidates.push(PathBuf::from("/Applications/Siril.app/Contents/MacOS/siril-cli"));
        candidates.push(PathBuf::from("/opt/homebrew/bin/siril-cli"));
        candidates.push(PathBuf::from("/usr/local/bin/siril-cli"));
        if let Some(home) = env::var_os("HOME") {
            let home = PathBuf::from(home);
            candidates.push(home.join("Applications/Siril.app/Contents/MacOS/siril-cli"));
        }
    }

    #[cfg(target_os = "windows")]
    {
        let mut roots: Vec<PathBuf> = Vec::new();
        for key in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Some(dir) = env::var_os(key) {
                roots.push(PathBuf::from(dir));
            }
        }
        if let Some(home) = env::var_os("USERPROFILE") {
            let home = PathBuf::from(home);
            roots.push(home.join("Desktop"));
            roots.push(home.join("Downloads"));
        }

        // Portable-Installationen: Ordner mit "siril" im Namen, CLI liegt in bin/.
        for root in &roots {
            if let Ok(entries) = fs::read_dir(root) {
                for entry in entries.filter_map(Result::ok) {
                    let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                    let path = entry.path();
                    if name.contains("siril") && path.is_dir() {
                        candidates.push(path.join("bin/siril-cli.exe"));
                        candidates.push(path.join("siril-cli.exe"));
                    }
                }
            }
        }
        candidates.extend(windows_candidates(&roots));
    }

    for candidate in candidates {
        if candidate.is_file() {
            return Ok(candidate);
        }
    }

    // AppImages in den üblichen Ordnern suchen (vor allem Linux).
    for dir in base_dirs() {
        if let Ok(entries) = fs::read_dir(&dir) {
            let mut appimages: Vec<PathBuf> = entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| is_appimage(p) && p.is_file())
                .collect();
            appimages.sort();
            if let Some(appimage) = appimages.first() {
                if let Ok(wrapper) = prepare_appimage(appimage) {
                    return Ok(wrapper);
                }
            }
        }
    }

    bail!("siril-cli wurde nicht gefunden. Bitte Siril installieren oder den Pfad in den Einstellungen setzen.")
}

/// Erzeugt einen Wrapper, der das AppImage als siril-cli aufruft.
#[cfg(unix)]
fn prepare_appimage(appimage: &Path) -> Result<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    if !appimage.is_file() {
        bail!("AppImage existiert nicht: {}", appimage.display());
    }

    let base = env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".siril-guide");
    let key = {
        let mut hash: u64 = 1469598103934665603;
        for byte in appimage.to_string_lossy().bytes() {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(1099511628211);
        }
        format!("{:x}", hash)
    };
    let work = base.join("appimages").join(&key);
    let root = work.join("squashfs-root");
    let cli = root.join("usr/bin/siril-cli");

    if !cli.is_file() {
        fs::create_dir_all(&work).context("AppImage-Arbeitsordner konnte nicht angelegt werden")?;
        let status = Command::new(appimage)
            .arg("--appimage-extract")
            .current_dir(&work)
            .status()
            .context("AppImage konnte nicht extrahiert werden")?;
        if !status.success() || !cli.is_file() {
            bail!("siril-cli konnte aus dem AppImage nicht extrahiert werden");
        }
    }

    let bin_dir = base.join("bin");
    fs::create_dir_all(&bin_dir)?;
    let wrapper = bin_dir.join(format!("siril-cli-{key}"));
    let script = format!(
        "#!/bin/bash\nexport APPDIR=\"{}\"\nexec \"$APPDIR/AppRun\" siril-cli \"$@\"\n",
        root.display()
    );
    fs::write(&wrapper, script)?;
    let mut permissions = fs::metadata(&wrapper)?.permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&wrapper, permissions)?;

    Ok(wrapper)
}

#[cfg(not(unix))]
fn prepare_appimage(_appimage: &Path) -> Result<PathBuf> {
    bail!("AppImages werden nur unter Linux unterstützt. Bitte den Siril-Installer für dieses System nutzen.")
}

/// Typische Windows-Installationspfade. Der InnoSetup-Installer von Siril
/// legt die Binaries in `bin/` ab – dieser Pfad wurde früher übersehen.
#[cfg(any(target_os = "windows", test))]
fn windows_candidates(roots: &[PathBuf]) -> Vec<PathBuf> {
    const SUFFIXES: [&str; 4] = [
        "Siril/bin/siril-cli.exe",
        "Siril/siril-cli.exe",
        "Programs/Siril/bin/siril-cli.exe",
        "Programs/Siril/siril-cli.exe",
    ];
    let mut out = Vec::new();
    for root in roots {
        for suffix in SUFFIXES {
            out.push(root.join(suffix));
        }
    }
    out
}

/// Lesbare Installationshilfe je Plattform.
pub fn install_hint() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "Siril von siril.org herunterladen und installieren. siril-cli liegt dann meist unter C:\\Program Files\\Siril\\bin\\siril-cli.exe."
    }
    #[cfg(target_os = "macos")]
    {
        "Siril von siril.org als .app installieren oder `brew install siril` verwenden. Danach siril-cli in den Einstellungen auswählen."
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        "Siril über die Paketverwaltung installieren, das AppImage von siril.org nutzen oder den AppImage-Pfad direkt in das Feld siril-cli eintragen."
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_kandidaten_enthalten_bin_pfad() {
        let roots = vec![PathBuf::from("C:/Program Files")];
        let candidates = windows_candidates(&roots);
        assert!(candidates
            .iter()
            .any(|p| p.to_string_lossy().contains("Siril/bin/siril-cli.exe")));
        assert!(candidates
            .iter()
            .any(|p| p.to_string_lossy().contains("Programs/Siril/bin/siril-cli.exe")));
    }
}
