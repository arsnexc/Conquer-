#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

fn main() {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1080.0, 740.0])
            .with_min_inner_size([780.0, 580.0])
            .with_title("Conquer — Chess.com / Lichess Analyzer"),
        ..Default::default()
    };
    if let Err(err) = eframe::run_native(
        "Conquer — Chess.com / Lichess Analyzer",
        options,
        Box::new(|_cc| Ok(Box::new(conquer::app::ConquerApp::new()))),
    ) {
        // Release builds have no console window (windows_subsystem), so a
        // silent exit would look like "nothing happened". Leave a log file
        // next to the exe instead.
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let _ = std::fs::write(
                    dir.join("conquer-error.txt"),
                    format!("Conquer failed to start its window: {err}\n"),
                );
            }
        }
    }
}
