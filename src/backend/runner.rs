use anyhow::{Context, Result};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::workflow::model::StepId;

pub enum JobEvent {
    Line(String),
}

pub struct Job {
    pub child: Child,
    pub rx: Receiver<JobEvent>,
    pub step: StepId,
    pub script_path: std::path::PathBuf,
}

impl Drop for Job {
    fn drop(&mut self) {
        // Kindprozess beenden, falls die App den Job verwirft.
        let _ = self.child.kill();
        let _ = std::fs::remove_file(&self.script_path);
    }
}

/// Startet siril-cli mit einem Script und liefert die Ausgabe Zeile für Zeile.
pub fn start(siril_cli: &Path, project_root: &Path, script: &str, step: StepId) -> Result<Job> {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let script_path = std::env::temp_dir().join(format!(
        "siril-guide-{}-{}-{}.ssf",
        std::process::id(),
        step.index(),
        nonce
    ));
    fs::write(&script_path, script)
        .with_context(|| format!("Script konnte nicht geschrieben werden: {}", script_path.display()))?;

    let mut child = Command::new(siril_cli)
        // siril-cli setzt sein Arbeitsverzeichnis sonst auf den konfigurierten
        // Standardordner und ignoriert das Prozess-CWD.
        .arg("-d")
        .arg(project_root)
        .arg("-s")
        .arg(&script_path)
        .current_dir(project_root)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("Konnte {} nicht starten", siril_cli.display()))?;

    let (tx, rx): (Sender<JobEvent>, Receiver<JobEvent>) = channel();

    if let Some(stdout) = child.stdout.take() {
        let tx_out = tx.clone();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx_out.send(JobEvent::Line(line)).is_err() {
                    break;
                }
            }
        });
    }
    if let Some(stderr) = child.stderr.take() {
        let tx_err = tx.clone();
        thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if tx_err.send(JobEvent::Line(format!("[stderr] {line}"))).is_err() {
                    break;
                }
            }
        });
    }
    drop(tx);

    Ok(Job {
        child,
        rx,
        step,
        script_path,
    })
}
