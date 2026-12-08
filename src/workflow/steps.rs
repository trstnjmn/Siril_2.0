use super::model::{Project, Settings, StepId};
use crate::i18n::{strings, Language};

pub struct StepDef {
    pub id: StepId,
    pub title: &'static str,
    pub purpose: &'static str,
    pub why: &'static str,
    pub needs: &'static str,
    pub tip: &'static str,
}

pub fn all_steps(lang: Language) -> Vec<StepDef> {
    let texts = strings(lang).steps;
    StepId::ALL
        .iter()
        .zip(texts.iter())
        .map(|(id, text)| StepDef {
            id: *id,
            title: text.title,
            purpose: text.purpose,
            why: text.why,
            needs: text.needs,
            tip: text.tip,
        })
        .collect()
}

/// Erzeugt die exakten siril-cli-Befehle für einen Schritt.
/// Die Syntax orientiert sich an den offiziellen Skripten scripts/OSC_Preprocessing.ssf
/// und scripts/Mono_Preprocessing.ssf von Siril 1.4.
pub fn commands_for(id: StepId, project: &Project, settings: &Settings) -> Vec<String> {
    let r = settings.reject_low;
    let h = settings.reject_high;
    let reject = format!("rej {} {}", r, h);
    let mut out = Vec::new();

    match id {
        StepId::Convert => {
            for (base, present) in [
                ("bias", project.has_bias),
                ("flat", project.has_flat),
                ("dark", project.has_dark),
                ("light", true),
            ] {
                if !present {
                    continue;
                }
                out.push(format!("cd process/{base}_src"));
                out.push(format!("convert {base} -out=.."));
                out.push("cd ../..".to_string());
            }
        }
        StepId::Bias => {
            out.push("cd process".to_string());
            if project.bias_count <= 1 {
                out.push("load bias_00001".to_string());
                out.push("save ../masters/bias_stacked".to_string());
            } else {
                out.push(format!(
                    "stack bias {} -nonorm -out=../masters/bias_stacked",
                    reject
                ));
            }
            out.push("cd ..".to_string());
        }
        StepId::Flat => {
            out.push("cd process".to_string());
            if project.has_bias {
                out.push("calibrate flat -bias=../masters/bias_stacked".to_string());
            }
            if project.flat_count <= 1 {
                out.push("load pp_flat_00001".to_string());
                out.push("save ../masters/pp_flat_stacked".to_string());
            } else {
                out.push(format!(
                    "stack pp_flat {} -norm=mul -out=../masters/pp_flat_stacked",
                    reject
                ));
            }
            out.push("cd ..".to_string());
        }
        StepId::Dark => {
            out.push("cd process".to_string());
            if project.dark_count <= 1 {
                out.push("load dark_00001".to_string());
                out.push("save ../masters/dark_stacked".to_string());
            } else {
                out.push(format!(
                    "stack dark {} -nonorm -out=../masters/dark_stacked",
                    reject
                ));
            }
            out.push("cd ..".to_string());
        }
        StepId::Calibrate => {
            let mut cmd = String::from("calibrate light");
            if project.has_dark {
                cmd.push_str(" -dark=../masters/dark_stacked");
            }
            if project.has_flat {
                cmd.push_str(" -flat=../masters/pp_flat_stacked");
            }
            if project.has_dark {
                cmd.push_str(" -cc=dark");
            }
            if project.camera == super::model::CameraKind::Osc {
                cmd.push_str(" -cfa -equalize_cfa -debayer");
            }
            out.push("cd process".to_string());
            out.push(cmd);
            out.push("cd ..".to_string());
        }
        StepId::Register => {
            out.push("cd process".to_string());
            out.push("register pp_light".to_string());
            out.push("cd ..".to_string());
        }
        StepId::Stack => {
            out.push("cd process".to_string());
            out.push(format!(
                "stack r_pp_light {} -norm=addscale -output_norm -32b -out=result",
                reject
            ));
            out.push("cd ..".to_string());
        }
        StepId::Finish => {
            out.push("cd process".to_string());
            out.push("load result".to_string());
            if settings.denoise {
                out.push("denoise -nocosmetic -mod=0.85".to_string());
            }
            if settings.flip {
                out.push("mirrorx -bottomup".to_string());
            }
            if settings.stretch {
                out.push("autostretch -linked".to_string());
            }
            out.push(format!("save ../{}_final", project.safe_name()));
            out.push("cd ..".to_string());
        }
    }
    out
}

/// Baut ein Siril-Script (SSF) aus den Befehlen.
pub fn build_script(commands: &[String]) -> String {
    // Siril verlangt die requires-Zeile als erste Zeile, sonst wird das Script
    // zwar als erfolgreich gemeldet, aber kein Befehl ausgeführt.
    let mut script = String::from("requires 1.3.4\n# Erzeugt von Siril Guide\n");
    for cmd in commands {
        script.push_str(cmd);
        script.push('\n');
    }
    script.push_str("close\n");
    script
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow::model::CameraKind;
    use std::path::PathBuf;

    fn project(camera: CameraKind, bias: bool, flat: bool, dark: bool) -> Project {
        Project {
            root: PathBuf::from("/tmp/projekt"),
            camera,
            target_name: "M 31".to_string(),
            has_bias: bias,
            has_flat: flat,
            has_dark: dark,
            bias_count: if bias { 20 } else { 0 },
            flat_count: if flat { 20 } else { 0 },
            dark_count: if dark { 20 } else { 0 },
            light_count: 60,
            bias_dir: bias.then_some("biases".to_string()),
            flat_dir: flat.then_some("flats".to_string()),
            dark_dir: dark.then_some("darks".to_string()),
            light_dir: "lights".to_string(),
        }
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn convert_matches_official_script() {
        let commands = commands_for(StepId::Convert, &project(CameraKind::Osc, true, true, true), &Settings::default());
        assert_eq!(
            commands,
            strings(&[
                "cd process/bias_src",
                "convert bias -out=..",
                "cd ../..",
                "cd process/flat_src",
                "convert flat -out=..",
                "cd ../..",
                "cd process/dark_src",
                "convert dark -out=..",
                "cd ../..",
                "cd process/light_src",
                "convert light -out=..",
                "cd ../..",
            ])
        );
    }

    #[test]
    fn convert_skips_missing_series() {
        let commands = commands_for(StepId::Convert, &project(CameraKind::Mono, false, true, false), &Settings::default());
        assert_eq!(
            commands,
            strings(&[
                "cd process/flat_src",
                "convert flat -out=..",
                "cd ../..",
                "cd process/light_src",
                "convert light -out=..",
                "cd ../..",
            ])
        );
    }

    #[test]
    fn master_frames_use_rejection_and_normalization() {
        let p = project(CameraKind::Osc, true, true, true);
        assert_eq!(
            commands_for(StepId::Bias, &p, &Settings::default()),
            strings(&["cd process", "stack bias rej 3 3 -nonorm -out=../masters/bias_stacked", "cd .."])
        );
        assert_eq!(
            commands_for(StepId::Flat, &p, &Settings::default()),
            strings(&[
                "cd process",
                "calibrate flat -bias=../masters/bias_stacked",
                "stack pp_flat rej 3 3 -norm=mul -out=../masters/pp_flat_stacked",
                "cd ..",
            ])
        );
        assert_eq!(
            commands_for(StepId::Dark, &p, &Settings::default()),
            strings(&["cd process", "stack dark rej 3 3 -nonorm -out=../masters/dark_stacked", "cd .."])
        );
    }

    #[test]
    fn calibrate_osc_sets_cfa_flags() {
        let commands = commands_for(
            StepId::Calibrate,
            &project(CameraKind::Osc, true, true, true),
            &Settings::default(),
        );
        assert_eq!(
            commands[1],
            "calibrate light -dark=../masters/dark_stacked -flat=../masters/pp_flat_stacked -cc=dark -cfa -equalize_cfa -debayer"
        );
    }

    #[test]
    fn calibrate_mono_leaves_cfa_flags_out() {
        let commands = commands_for(
            StepId::Calibrate,
            &project(CameraKind::Mono, true, true, true),
            &Settings::default(),
        );
        assert_eq!(
            commands[1],
            "calibrate light -dark=../masters/dark_stacked -flat=../masters/pp_flat_stacked -cc=dark"
        );
    }

    #[test]
    fn calibrate_without_masters_omits_options() {
        let commands = commands_for(
            StepId::Calibrate,
            &project(CameraKind::Mono, false, false, false),
            &Settings::default(),
        );
        assert_eq!(commands[1], "calibrate light");
    }

    #[test]
    fn stack_and_finish_match_official_script() {
        let p = project(CameraKind::Osc, true, true, true);
        assert_eq!(
            commands_for(StepId::Stack, &p, &Settings::default()),
            strings(&[
                "cd process",
                "stack r_pp_light rej 3 3 -norm=addscale -output_norm -32b -out=result",
                "cd ..",
            ])
        );
        assert_eq!(
            commands_for(StepId::Finish, &p, &Settings::default()),
            strings(&[
                "cd process",
                "load result",
                "denoise -nocosmetic -mod=0.85",
                "mirrorx -bottomup",
                "autostretch -linked",
                "save ../M_31_final",
                "cd ..",
            ])
        );
    }

    #[test]
    fn einzelnes_bild_wird_geladen_statt_gestackt() {
        let mut p = project(CameraKind::Osc, true, true, true);
        p.bias_count = 1;
        p.flat_count = 1;
        p.dark_count = 1;
        let settings = Settings::default();
        assert_eq!(
            commands_for(StepId::Bias, &p, &settings)[1],
            "load bias_00001"
        );
        assert_eq!(
            commands_for(StepId::Flat, &p, &settings)[2],
            "load pp_flat_00001"
        );
        assert_eq!(
            commands_for(StepId::Dark, &p, &settings)[1],
            "load dark_00001"
        );
    }

    #[test]
    fn script_ends_with_close() {
        let script = build_script(&strings(&["cd process", "register pp_light"]));
        assert!(script.starts_with("requires 1.3.4\n"));
        assert!(script.contains("# Erzeugt von Siril Guide\n"));
        assert!(script.ends_with("cd process\nregister pp_light\nclose\n"));
    }
}
