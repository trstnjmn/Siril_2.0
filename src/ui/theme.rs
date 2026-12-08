//! Design-System für Siril Guide: neutrale, kontrastreiche Oberfläche mit
//! dezenten Astro-Akzenten (Nebula-Violett/Cyan, Aurora-Grün, Sternengold).

use egui::{Color32, Context, Frame, Margin, Response, Rounding, Stroke, Ui, Vec2};

// Dunkle Akzente, damit weiße Schrift mindestens WCAG AA (4,5:1) erreicht.
pub const ACCENT: Color32 = Color32::from_rgb(79, 70, 229);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(49, 46, 129);
pub const CYAN: Color32 = Color32::from_rgb(8, 96, 94);
pub const SUCCESS: Color32 = Color32::from_rgb(17, 110, 78);
pub const WARNING: Color32 = Color32::from_rgb(150, 88, 5);
pub const DANGER: Color32 = Color32::from_rgb(176, 42, 50);
// Mittelton, der auf hellem und dunklem Grund lesbar bleibt.
pub const MUTED: Color32 = Color32::from_rgb(100, 112, 132);

pub fn apply(ctx: &Context, dark: bool) {
    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    if dark {
        // Neutrales Dunkelgrau statt tiefblauem Nachthimmel.
        visuals.window_fill = Color32::from_rgb(26, 29, 36);
        visuals.panel_fill = Color32::from_rgb(32, 36, 44);
        visuals.extreme_bg_color = Color32::from_rgb(20, 23, 29);
        visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(38, 43, 52);
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(47, 53, 64);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(60, 68, 82);
        visuals.widgets.active.bg_fill = Color32::from_rgb(70, 76, 130);
        visuals.widgets.noninteractive.fg_stroke.color = Color32::from_rgb(206, 213, 224);
    } else {
        // Helles, ruhiges Grau mit klar dunklem Text.
        visuals.window_fill = Color32::from_rgb(242, 245, 250);
        visuals.panel_fill = Color32::from_rgb(255, 255, 255);
        visuals.extreme_bg_color = Color32::from_rgb(236, 240, 246);
        visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(255, 255, 255);
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(234, 238, 245);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(220, 227, 239);
        visuals.widgets.active.bg_fill = Color32::from_rgb(214, 220, 250);
        visuals.widgets.noninteractive.fg_stroke.color = Color32::from_rgb(40, 48, 62);
    }

    visuals.selection.bg_fill = Color32::from_rgb(210, 216, 248);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.hyperlink_color = ACCENT;
    visuals.widgets.inactive.rounding = Rounding::same(8.0);
    visuals.widgets.hovered.rounding = Rounding::same(8.0);
    visuals.widgets.active.rounding = Rounding::same(8.0);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(10.0, 8.0);
    style.spacing.button_padding = Vec2::new(14.0, 8.0);
    style.spacing.window_margin = Margin::same(16.0);
    style.spacing.scroll.bar_width = 9.0;
    // Labels sollen nicht wie Textfelder einen I-Beam-Cursor anzeigen.
    style.interaction.selectable_labels = false;
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::proportional(15.0),
    );
    style.text_styles.insert(
        egui::TextStyle::Heading,
        egui::FontId::proportional(23.0),
    );
    style.text_styles.insert(
        egui::TextStyle::Button,
        egui::FontId::proportional(14.0),
    );
    style.text_styles.insert(
        egui::TextStyle::Small,
        egui::FontId::proportional(12.0),
    );
    style.text_styles.insert(
        egui::TextStyle::Monospace,
        egui::FontId::monospace(13.0),
    );
    ctx.set_style(style);
}

/// Sanfte Füllfarbe für sekundäre Karten/Buttons, je nach Modus.
pub fn soft_fill(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        ACCENT_SOFT
    } else {
        Color32::from_rgb(226, 230, 250)
    }
}

pub fn danger_fill(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(72, 28, 38)
    } else {
        Color32::from_rgb(255, 235, 236)
    }
}

pub fn success_fill(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(20, 58, 52)
    } else {
        Color32::from_rgb(230, 248, 240)
    }
}

/// Karten-Oberfläche mit weichem Schatten und runden Ecken.
pub fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    card_with_fill(ui, None, add);
}

pub fn card_with_fill(ui: &mut Ui, fill: Option<Color32>, add: impl FnOnce(&mut Ui)) {
    let full_width = ui.available_width();
    let base = if ui.visuals().dark_mode {
        Color32::from_rgb(40, 45, 55)
    } else {
        Color32::from_rgb(255, 255, 255)
    };
    let frame = Frame {
        inner_margin: Margin::same(16.0),
        rounding: Rounding::same(12.0),
        fill: fill.unwrap_or(base),
        stroke: Stroke::new(1.0_f32, subtle_border(ui)),
        shadow: egui::epaint::Shadow {
            offset: Vec2::new(0.0, 3.0),
            blur: 8.0,
            spread: 0.0,
            color: Color32::from_black_alpha(25),
        },
        ..Default::default()
    };
    frame.show(ui, |ui| {
        ui.set_min_width((full_width - 40.0).max(120.0));
        add(ui);
    });
}

pub fn subtle_border(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(62, 69, 82)
    } else {
        Color32::from_rgb(215, 222, 233)
    }
}

/// Primärbutton mit Akzentfarbe.
pub fn primary_button(text: impl Into<egui::WidgetText>) -> egui::Button<'static> {
    let text = text.into().color(Color32::WHITE);
    egui::Button::new(text)
        .fill(ACCENT)
        .rounding(Rounding::same(9.0))
        .min_size(Vec2::new(150.0, 36.0))
}

/// Sekundärbutton mit dezentem Rahmen.
pub fn secondary_button(text: impl Into<egui::WidgetText>) -> egui::Button<'static> {
    egui::Button::new(text).rounding(Rounding::same(9.0))
}

/// Kleine farbige Status-Markierung.
pub fn pill(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(text.chars().count() as f32 * 7.0 + 18.0, 22.0),
        egui::Sense::hover(),
    );
    if ui.is_rect_visible(rect) {
        ui.painter().rect_filled(rect, Rounding::same(11.0), color);
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            text,
            egui::FontId::proportional(12.0),
            Color32::WHITE,
        );
    }
    response
}

/// Abschnittsüberschrift mit Icon.
pub fn section_title(ui: &mut Ui, icon: &str, title: &str) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(icon).size(16.0));
        ui.label(egui::RichText::new(title).strong().size(15.0));
    });
}

/// Nummerierter Schritt-Kreis für die Seitenleiste.
pub fn step_circle(ui: &mut Ui, number: usize, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(24.0), egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().circle_filled(rect.center(), 11.0, color);
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            number.to_string(),
            egui::FontId::proportional(12.0),
            Color32::WHITE,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(color: Color32) -> f32 {
        let channel = |v: u8| {
            let s = v as f32 / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
    }

    fn contrast(a: Color32, b: Color32) -> f32 {
        let (light, dark) = if luminance(a) > luminance(b) {
            (luminance(a), luminance(b))
        } else {
            (luminance(b), luminance(a))
        };
        (light + 0.05) / (dark + 0.05)
    }

    /// WCAG AA verlangt für normale Schrift mindestens 4,5:1.
    #[test]
    fn weisse_schrift_auf_akzenten_ist_lesbar() {
        for color in [ACCENT, CYAN, SUCCESS, WARNING, DANGER] {
            let ratio = contrast(Color32::WHITE, color);
            assert!(
                ratio >= 4.5,
                "Weiß auf {color:?} hat nur {ratio:.2}:1 Kontrast"
            );
        }
    }
}
