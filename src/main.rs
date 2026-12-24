#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

use std::io::Write;

fn sidecar_file(name: &str) -> Option<std::path::PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(name)))
}

fn log_error(message: &str) {
    if let Some(path) = sidecar_file("conquer-error.txt") {
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = writeln!(file, "{message}");
        }
    }
}

#[cfg(windows)]
fn show_error_dialog(message: &str) {
    use std::ffi::CString;
    use winapi::um::winuser::MessageBoxA;
    if let (Ok(text), Ok(caption)) = (CString::new(message), CString::new("Conquer failed to start")) {
        unsafe {
            MessageBoxA(
                std::ptr::null_mut(),
                text.as_ptr(),
                caption.as_ptr(),
                0x0001_0000, // MB_ICONERROR
            );
        }
    }
}

#[cfg(not(windows))]
fn show_error_dialog(message: &str) {
    eprintln!("{message}");
}

fn main() {
    // Release builds have no console window (windows_subsystem), so a panic
    // would otherwise look like "nothing happened". Record it and show a
    // dialog, and drop a marker file proving the process actually started.
    if let Some(path) = sidecar_file("conquer-started.txt") {
        let _ = std::fs::write(path, format!("Conquer started at {:?}\n", std::time::SystemTime::now()));
    }
    std::panic::set_hook(Box::new(|info| {
        let message = format!("Conquer panicked: {info}");
        log_error(&message);
        show_error_dialog(&message);
    }));

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1080.0, 740.0])
            .with_min_inner_size([780.0, 580.0])
            .with_title("Conquer — Chess.com / Lichess Analyzer")
            .with_active(true),
        ..Default::default()
    };
    if let Err(err) = eframe::run_native(
        "Conquer — Chess.com / Lichess Analyzer",
        options,
        Box::new(|_cc| Ok(Box::new(conquer::app::ConquerApp::new()))),
    ) {
        let message = format!("Conquer failed to start its window: {err}");
        log_error(&message);
        show_error_dialog(&message);
    }
}
