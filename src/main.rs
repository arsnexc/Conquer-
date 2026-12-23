fn main() {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1080.0, 740.0])
            .with_min_inner_size([780.0, 580.0])
            .with_title("Conquer — Lichess Window Analyzer"),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "Conquer — Lichess Window Analyzer",
        options,
        Box::new(|_cc| Ok(Box::new(conquer::app::ConquerApp::new()))),
    );
}
