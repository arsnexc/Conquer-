//! Tiny key=value settings file, stored next to the executable.
//! Deliberately dependency-free: engine path, search settings, orientation
//! and the calibrated board rectangle survive restarts.

use crate::detect::BoardRect;
use crate::uci::EngineSettings;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Settings {
    pub engine: EngineSettings,
    pub white_at_bottom: bool,
    pub white_to_move: bool,
    pub board_rect: Option<BoardRect>,
    pub watch: bool,
    /// Real-time scanner: capture interval while watching (milliseconds).
    pub scan_interval_ms: u32,
    /// Real-time scanner: how many consecutive identical detections must
    /// agree before a position is committed (debounces piece animation).
    pub stable_frames: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            engine: EngineSettings::default(),
            white_at_bottom: true,
            white_to_move: true,
            board_rect: None,
            watch: false,
            scan_interval_ms: 600,
            stable_frames: 2,
        }
    }
}

pub fn settings_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("conquer-settings.txt")
}

fn get<'a>(lines: &[(&'a str, &'a str)], key: &str) -> Option<&'a str> {
    lines.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

pub fn load() -> Settings {
    let mut settings = Settings::default();
    let Ok(text) = std::fs::read_to_string(settings_path()) else {
        return settings;
    };
    let parsed: Vec<(&str, &str)> = text
        .lines()
        .filter_map(|line| {
            let (key, value) = line.split_once('=')?;
            Some((key.trim(), value.trim()))
        })
        .collect();
    if let Some(v) = get(&parsed, "engine_path") {
        if !v.is_empty() {
            settings.engine.path = v.to_string();
        }
    }
    if let Some(v) = get(&parsed, "depth") {
        settings.engine.depth = v.parse().unwrap_or(0);
    }
    if let Some(v) = get(&parsed, "movetime_ms") {
        settings.engine.movetime_ms = v.parse().unwrap_or(2000);
    }
    if let Some(v) = get(&parsed, "threads") {
        settings.engine.threads = v.parse().unwrap_or(2);
    }
    if let Some(v) = get(&parsed, "hash_mb") {
        settings.engine.hash_mb = v.parse().unwrap_or(256);
    }
    if let Some(v) = get(&parsed, "white_at_bottom") {
        settings.white_at_bottom = v == "true";
    }
    if let Some(v) = get(&parsed, "white_to_move") {
        settings.white_to_move = v == "true";
    }
    if let Some(v) = get(&parsed, "watch") {
        settings.watch = v == "true";
    }
    if let Some(v) = get(&parsed, "scan_interval_ms") {
        settings.scan_interval_ms = v.parse().unwrap_or(600).clamp(200, 5000);
    }
    if let Some(v) = get(&parsed, "stable_frames") {
        settings.stable_frames = v.parse().unwrap_or(2).clamp(1, 6);
    }
    if let (Some(x), Some(y), Some(w), Some(h)) = (
        get(&parsed, "board_x").and_then(|v| v.parse::<f32>().ok()),
        get(&parsed, "board_y").and_then(|v| v.parse::<f32>().ok()),
        get(&parsed, "board_w").and_then(|v| v.parse::<f32>().ok()),
        get(&parsed, "board_h").and_then(|v| v.parse::<f32>().ok()),
    ) {
        let rect = BoardRect { x, y, w, h };
        if rect.is_valid() {
            settings.board_rect = Some(rect);
        }
    }
    settings
}

pub fn save(settings: &Settings) -> Result<(), String> {
    let rect = settings.board_rect;
    let text = format!(
        "engine_path={}\ndepth={}\nmovetime_ms={}\nthreads={}\nhash_mb={}\nwhite_at_bottom={}\nwhite_to_move={}\nwatch={}\nscan_interval_ms={}\nstable_frames={}\nboard_x={}\nboard_y={}\nboard_w={}\nboard_h={}\n",
        settings.engine.path,
        settings.engine.depth,
        settings.engine.movetime_ms,
        settings.engine.threads,
        settings.engine.hash_mb,
        settings.white_at_bottom,
        settings.white_to_move,
        settings.watch,
        settings.scan_interval_ms,
        settings.stable_frames,
        rect.map(|r| r.x).unwrap_or(0.0),
        rect.map(|r| r.y).unwrap_or(0.0),
        rect.map(|r| r.w).unwrap_or(0.0),
        rect.map(|r| r.h).unwrap_or(0.0),
    );
    std::fs::write(settings_path(), text).map_err(|e| e.to_string())
}

/// Default engine location: `stockfish.exe` next to Conquer.exe if present,
/// otherwise the bare name (found on PATH) so the app still works when the
/// user keeps the engine alongside it or installs it system-wide.
pub fn default_engine_path() -> String {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join("stockfish.exe");
            if candidate.exists() {
                return candidate.to_string_lossy().into_owned();
            }
        }
    }
    "stockfish.exe".to_string()
}
