mod app;
mod backend;
mod fits;
mod i18n;
mod ui;
mod workflow;

/// Fenster-Icon aus dem mitgelieferten Logo (im Binary eingebettet).
fn window_icon() -> Option<egui::IconData> {
    let image = image::load_from_memory(include_bytes!("../assets/logo.png")).ok()?;
    let image = image
        .resize_exact(64, 64, image::imageops::FilterType::Lanczos3)
        .to_rgba8();
    Some(egui::IconData {
        rgba: image.into_raw(),
        width: 64,
        height: 64,
    })
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 780.0])
            .with_min_inner_size([860.0, 620.0])
            .with_title("Siril Guide – Astro-Stacking Assistent")
            .with_icon(window_icon().unwrap_or_else(|| egui::IconData::default())),
        ..Default::default()
    };

    eframe::run_native(
        "Siril Guide",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    )
}
