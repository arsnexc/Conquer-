#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

use std::io::Write;

fn error_log_path() -> Option<std::path::PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("conquer-error.txt")))
}

fn log_error(message: &str) {
    if let Some(path) = error_log_path() {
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
    use winapi::shared::minwindef::UINT;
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
    // would otherwise look like "nothing happened". Record it in a file.
    std::panic::set_hook(Box::new(|info| {
        log_error(&format!("Conquer panicked: {info}"));
    }));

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
        let message = format!("Conquer failed to start its window: {err}");
        log_error(&message);
        show_error_dialog(&message);
    }
}
