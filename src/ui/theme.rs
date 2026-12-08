//! Design-System für Siril Guide.
//! Farben, Abstände und wiederkehrende Widgets an einem Ort, damit die Oberfläche
//! auf allen drei Plattformen identisch und modern aussieht.

use egui::{Color32, Context, Frame, Margin, Response, Rounding, Stroke, Ui, Vec2};

// Astro-Palette: tiefer Nachthimmel, Nebula-Violett, Aurora-Grün, Sternengold.
pub const ACCENT: Color32 = Color32::from_rgb(129, 140, 248);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(158, 166, 255);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(49, 46, 129);
pub const CYAN: Color32 = Color32::from_rgb(94, 234, 212);
pub const SUCCESS: Color32 = Color32::from_rgb(52, 211, 153);
pub const WARNING: Color32 = Color32::from_rgb(251, 191, 36);
pub const DANGER: Color32 = Color32::from_rgb(248, 113, 113);
pub const MUTED: Color32 = Color32::from_rgb(148, 163, 184);

pub fn apply(ctx: &Context, dark: bool) {
    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    if dark {
        visuals.window_fill = Color32::from_rgb(10, 14, 28);
        visuals.panel_fill = Color32::from_rgb(14, 19, 36);
        visuals.extreme_bg_color = Color32::from_rgb(8, 11, 24);
        visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(20, 26, 46);
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(28, 35, 60);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(40, 50, 82);
        visuals.widgets.hovered.fg_stroke.color = ACCENT_HOVER;
        visuals.widgets.active.bg_fill = ACCENT_SOFT;
    } else {
        visuals.widgets.active.bg_fill = ACCENT;
    }

    visuals.selection.bg_fill = ACCENT_SOFT;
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
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::proportional(14.0),
    );
    style.text_styles.insert(
        egui::TextStyle::Heading,
        egui::FontId::proportional(22.0),
    );
    style.text_styles.insert(
        egui::TextStyle::Button,
        egui::FontId::proportional(14.0),
    );
    style.text_styles.insert(
        egui::TextStyle::Small,
        egui::FontId::proportional(11.0),
    );
    style.text_styles.insert(
        egui::TextStyle::Monospace,
        egui::FontId::monospace(12.0),
    );
    ctx.set_style(style);
}

/// Zeichnet einen dezenten Sternenhimmel-Hintergrund mit Nebula-Schleiern.
/// Deterministisch, damit die Sterne bei jedem Frame an gleicher Position stehen.
pub fn space_background(ui: &mut Ui) {
    if !ui.visuals().dark_mode {
        return;
    }
    let rect = ui.max_rect();
    let painter = ui.painter();
    let side = rect.width().min(rect.height());

    for (fx, fy, radius, color, alpha) in [
        (0.12, 0.18, 0.55, ACCENT, 16),
        (0.88, 0.78, 0.50, CYAN, 11),
        (0.60, 0.05, 0.40, ACCENT, 9),
    ] {
        painter.circle_filled(
            egui::pos2(rect.min.x + rect.width() * fx, rect.min.y + rect.height() * fy),
            radius * side,
            Color32::from_rgba_premultiplied(color.r(), color.g(), color.b(), alpha),
        );
    }

    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = || {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 11) as f64 / u64::MAX as f64
    };

    for _ in 0..160 {
        let x = rect.min.x + next() as f32 * rect.width();
        let y = rect.min.y + next() as f32 * rect.height();
        let size = 0.5 + next() as f32 * 1.2;
        let alpha = 45 + (next() * 130.0) as u8;
        painter.circle_filled(egui::pos2(x, y), size, Color32::from_white_alpha(alpha));
    }
}

/// Karten-Oberfläche mit weichem Schatten und runden Ecken.
pub fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    card_with_fill(ui, None, add);
}

pub fn card_with_fill(ui: &mut Ui, fill: Option<Color32>, add: impl FnOnce(&mut Ui)) {
    let visuals = ui.visuals();
    let base = if visuals.dark_mode {
        Color32::from_rgb(22, 29, 50)
    } else {
        Color32::from_rgb(248, 250, 255)
    };
    let frame = Frame {
        inner_margin: Margin::same(16.0),
        rounding: Rounding::same(12.0),
        fill: fill.unwrap_or(base),
        stroke: Stroke::new(1.0_f32, subtle_border(ui)),
        shadow: egui::epaint::Shadow {
            offset: Vec2::new(0.0, 4.0),
            blur: 12.0,
            spread: 0.0,
            color: Color32::from_black_alpha(35),
        },
        ..Default::default()
    };
    frame.show(ui, add);
}

pub fn subtle_border(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(44, 54, 86)
    } else {
        Color32::from_rgb(214, 222, 238)
    }
}

/// Primärbutton mit Akzentfarbe.
pub fn primary_button(text: impl Into<egui::WidgetText>) -> egui::Button<'static> {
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
            egui::FontId::proportional(11.0),
            Color32::WHITE,
        );
    }
    response
}

/// Abschnittsüberschrift mit Icon.
pub fn section_title(ui: &mut Ui, icon: &str, title: &str) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(icon).size(17.0));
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
            egui::FontId::proportional(11.0),
            Color32::WHITE,
        );
    }
}
