#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

use std::io::Write;

fn sidecar_file(name: &str) -> Option<std::path::PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(name)))
}

/// Append a timestamped stage line to conquer-log.txt, so a silent failure
/// can be diagnosed from the file alone.
fn stage(message: &str) {
    if let Some(path) = sidecar_file("conquer-log.txt") {
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = writeln!(
                file,
                "[{:?}] {message}",
                std::time::SystemTime::now()
            );
        }
    }
}

fn log_error(message: &str) {
    stage(message);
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

fn build_options() -> eframe::NativeOptions {
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1080.0, 740.0])
            .with_min_inner_size([780.0, 580.0])
            .with_title("Conquer — Chess.com / Lichess Analyzer")
            .with_active(true),
        ..Default::default()
    }
}

fn main() {
    stage("main entered");
    std::panic::set_hook(Box::new(|info| {
        let message = format!("Conquer panicked: {info}");
        log_error(&message);
        show_error_dialog(&message);
    }));

    // First attempt: sized, active window. If window creation fails (odd
    // DPI/monitor setup), retry once with a plain default viewport before
    // giving up.
    stage("calling run_native (1080x740, active)");
    match eframe::run_native(
        "Conquer — Chess.com / Lichess Analyzer",
        build_options(),
        Box::new(|_cc| Ok(Box::new(conquer::app::ConquerApp::new()))),
    ) {
        Ok(()) => stage("run_native returned Ok (GUI closed normally)"),
        Err(first_err) => {
            stage(&format!("run_native attempt 1 failed: {first_err}"));
            stage("retrying with default viewport");
            match eframe::run_native(
                "Conquer — Chess.com / Lichess Analyzer",
                eframe::NativeOptions::default(),
                Box::new(|_cc| Ok(Box::new(conquer::app::ConquerApp::new()))),
            ) {
                Ok(()) => stage("run_native attempt 2 returned Ok"),
                Err(second_err) => {
                    let message = format!(
                        "Conquer failed to start its window.\nAttempt 1: {first_err}\nAttempt 2: {second_err}"
                    );
                    log_error(&message);
                    show_error_dialog(&message);
                }
            }
        }
    }
}
