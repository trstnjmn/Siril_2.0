mod app;
mod backend;
mod fits;
mod i18n;
mod ui;
mod workflow;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 780.0])
            .with_min_inner_size([860.0, 620.0])
            .with_title("Siril Guide – Astro-Stacking Assistent"),
        ..Default::default()
    };

    eframe::run_native(
        "Siril Guide",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    )
}
