//! Update-Prüfung über die GitHub-Releases-API und Installation der passenden
//! Plattform-Binary. Der eigentliche Austausch läuft in einem kleinen Helper-
//! Prozess, damit die laufende Anwendung nicht „im eigenen File" schreiben muss.

use anyhow::{Context, Result};
use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

#[derive(Clone, Debug)]
pub struct UpdateInfo {
    pub version: String,
    pub url: String,
    pub asset_name: String,
}

/// Vergleicht zwei `x.y.z`-Versionen. Gibt false zurück, wenn die Version
/// nicht eindeutig vergleichbar ist (dann wird kein Update angeboten).
pub fn is_newer(latest: &str, current: &str) -> bool {
    fn parse(s: &str) -> Option<(u64, u64, u64)> {
        let cleaned = s.trim().trim_start_matches('v');
        let mut parts = cleaned.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next().unwrap_or("0").parse().ok()?;
        let patch = parts.next().unwrap_or("0").parse().ok()?;
        Some((major, minor, patch))
    }
    match (parse(latest), parse(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

fn asset_name() -> &'static str {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        "siril-guide-windows-x86_64.exe"
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "siril-guide-macos-aarch64"
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        "siril-guide-macos-x86_64"
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        "siril-guide-linux-x86_64"
    }
    #[cfg(not(any(
        all(target_os = "windows", target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "x86_64")
    )))]
    {
        ""
    }
}

/// Fragt das neueste Release ab. `repo` hat die Form "owner/name".
pub fn check(repo: &str) -> Result<Option<UpdateInfo>> {
    if repo.trim().is_empty() || !repo.contains('/') {
        anyhow::bail!("Bitte ein GitHub-Repository im Formular 'owner/name' eintragen.");
    }
    let url = format!("https://api.github.com/repos/{}/releases/latest", repo.trim());
    let response = ureq::get(&url)
        .set("User-Agent", "siril-guide-updater")
        .set("Accept", "application/vnd.github+json")
        .call()
        .context("GitHub nicht erreichbar")?;
    let release: Release = response
        .into_json()
        .context("Release-Antwort konnte nicht gelesen werden")?;

    let version = release.tag_name.trim().to_string();
    if !is_newer(&version, VERSION) {
        return Ok(None);
    }

    let wanted = asset_name();
    if wanted.is_empty() {
        anyhow::bail!("Für diese Plattform gibt es kein Update-Asset.");
    }
    let asset = release
        .assets
        .iter()
        .find(|a| a.name == wanted)
        .with_context(|| format!("Kein Update-Asset '{wanted}' im Release gefunden"))?;

    Ok(Some(UpdateInfo {
        version,
        url: asset.browser_download_url.clone(),
        asset_name: asset.name.clone(),
    }))
}

pub fn update_dir() -> PathBuf {
    let base = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join(".siril-guide").join("updates")
}

/// Lädt das Update herunter und gibt den Pfad der Datei zurück.
pub fn download(info: &UpdateInfo) -> Result<PathBuf> {
    fs::create_dir_all(update_dir())?;
    let path = update_dir().join(&info.asset_name);
    let response = ureq::get(&info.url)
        .set("User-Agent", "siril-guide-updater")
        .call()
        .context("Download fehlgeschlagen")?;
    let mut file = fs::File::create(&path)?;
    std::io::copy(&mut response.into_reader(), &mut file)?;
    make_executable(&path)?;
    Ok(path)
}

#[cfg(unix)]
fn make_executable(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = fs::metadata(path)?.permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(path, permissions)?;
    Ok(())
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> Result<()> {
    Ok(())
}

/// Startet den Helper, der die laufende App ersetzt und neu startet.
pub fn install(new_binary: &Path) -> Result<()> {
    let current = std::env::current_exe()?;
    let helper_name = if cfg!(windows) {
        "siril-guide-updater.exe"
    } else {
        "siril-guide-updater"
    };
    let helper = update_dir().join(helper_name);

    fs::copy(&current, &helper).context("Update-Helper konnte nicht kopiert werden")?;
    make_executable(&helper)?;

    Command::new(&helper)
        .arg("--apply-update")
        .arg(new_binary)
        .arg(&current)
        .spawn()
        .context("Update-Helper konnte nicht gestartet werden")?;
    Ok(())
}

/// Wird vom Helper mit `--apply-update` aufgerufen.
pub fn apply_update(new_binary: &Path, target: &Path) -> Result<()> {
    // Der Hauptprozess muss zuerst beendet sein, bevor wir die Datei ersetzen.
    thread::sleep(Duration::from_millis(700));

    #[cfg(windows)]
    {
        let old = target.with_extension("exe.old");
        let _ = fs::remove_file(&old);
        fs::rename(target, &old)?;
        fs::copy(new_binary, target)?;
        let _ = fs::remove_file(old);
    }

    #[cfg(not(windows))]
    {
        let temporary = target.with_extension("new");
        fs::copy(new_binary, &temporary)?;
        make_executable(&temporary)?;
        fs::rename(&temporary, target)?;
    }

    Command::new(target).spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versionsvergleich() {
        assert!(is_newer("1.5.0", "1.4.5"));
        assert!(is_newer("v1.4.6", "1.4.5"));
        assert!(!is_newer("1.4.5", "1.4.5"));
        assert!(!is_newer("1.3.9", "1.4.5"));
        assert!(!is_newer("unbekannt", "1.4.5"));
    }
}
