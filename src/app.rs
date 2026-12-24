//! egui front-end: pick a chess.com (or Lichess) browser window, calibrate
//! the board rectangle, watch the position in real time, and read
//! Stockfish's best move.

use crate::chess::{self, Board, Color, Kind, Piece};
use crate::config::{self, Settings};
use crate::detect::{self, BoardRect, DetectedSquare, ImageData};
use crate::uci::{Engine, EngineEvent, InfoLine};
use crate::window::{self, WindowInfo};
use std::time::{Duration, Instant};

const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const LIGHT_SQUARE: egui::Color32 = egui::Color32::from_rgb(235, 236, 208);
const DARK_SQUARE: egui::Color32 = egui::Color32::from_rgb(116, 149, 82);
const ACCENT: egui::Color32 = egui::Color32::from_rgb(255, 193, 7);
const LOW_CONF: egui::Color32 = egui::Color32::from_rgb(255, 120, 40);

#[derive(Clone, Debug)]
struct BestResult {
    uci: String,
    ponder: Option<String>,
    san: Option<String>,
}

pub struct ConquerApp {
    settings: Settings,
    windows: Vec<WindowInfo>,
    selected_window: Option<usize>,
    capture: Option<ImageData>,
    preview: Option<egui::TextureHandle>,
    last_image_rect: Option<egui::Rect>,
    drag_start: Option<(f32, f32)>,
    detected: [DetectedSquare; 64],
    has_detection: bool,
    fen: String,
    engine: Option<Engine>,
    engine_name: String,
    analyzing: bool,
    info: Option<InfoLine>,
    best: Option<BestResult>,
    last_analyzed_fen: String,
    watch: bool,
    last_watch: Instant,
    /// Real-time scanner state: the detection currently being stabilised.
    scan_candidate: String,
    candidate_count: u32,
    last_scan: Instant,
    scan_count: u64,
    /// Last position that survived the stability check.
    last_committed_fen: String,
    status: String,
    log: Vec<String>,
}

impl ConquerApp {
    pub fn new() -> Self {
        let mut settings = config::load();
        if settings.engine.path == "stockfish.exe" {
            settings.engine.path = config::default_engine_path();
        }
        let windows = window::list_windows();
        // Prefer a chess.com tab, then a Lichess tab.
        let selected_window = windows
            .iter()
            .enumerate()
            .min_by_key(|(_, w)| window::site_priority(&w.title))
            .map(|(i, _)| i);
        let initial_watch = settings.watch;
        Self {
            settings,
            windows,
            selected_window,
            capture: None,
            preview: None,
            last_image_rect: None,
            drag_start: None,
            detected: [DetectedSquare::empty(); 64],
            has_detection: false,
            fen: START_FEN.to_string(),
            engine: None,
            engine_name: String::new(),
            analyzing: false,
            info: None,
            best: None,
            last_analyzed_fen: String::new(),
            watch: initial_watch,
            last_watch: Instant::now(),
            scan_candidate: String::new(),
            candidate_count: 0,
            last_scan: Instant::now(),
            scan_count: 0,
            last_committed_fen: String::new(),
            status: "Pick the chess.com window, then Auto-calibrate — or drag a rectangle over the 8x8 board."
                .to_string(),
            log: Vec::new(),
        }
    }

    fn log(&mut self, message: String) {
        self.log.push(message);
        if self.log.len() > 200 {
            self.log.remove(0);
        }
    }

    fn set_status(&mut self, message: impl Into<String>) {
        self.status = message.into();
    }

    fn refresh_windows(&mut self) {
        self.windows = window::list_windows();
        self.selected_window = self
            .windows
            .iter()
            .enumerate()
            .min_by_key(|(_, w)| window::site_priority(&w.title))
            .map(|(i, _)| i);
        self.set_status(if self.windows.is_empty() {
            "No visible windows found."
        } else {
            "Window list refreshed. Select the chess.com window."
        });
    }

    fn selected_hwnd(&self) -> Option<isize> {
        self.selected_window
            .and_then(|i| self.windows.get(i))
            .map(|w| w.hwnd)
    }

    fn capture_selected(&mut self, ctx: &egui::Context) {
        let Some(hwnd) = self.selected_hwnd() else {
            self.set_status("Select a window first.");
            return;
        };
        match window::capture_window(hwnd) {
            Ok(image) => {
                self.build_preview(ctx, &image);
                self.capture = Some(image);
                self.set_status("Window captured. Drag a rectangle over the board to calibrate.");
            }
            Err(e) => self.set_status(format!("Capture failed: {e}")),
        }
    }

    /// Find the chess.com board in the selected window automatically
    /// (flat brown/green/blue/purple themes) and calibrate from it.
    fn autocalibrate(&mut self, ctx: &egui::Context) {
        let Some(hwnd) = self.selected_hwnd() else {
            self.set_status("Select a chess.com window first.");
            return;
        };
        match window::capture_window(hwnd) {
            Ok(image) => {
                self.build_preview(ctx, &image);
                self.capture = Some(image.clone());
                match detect::autodetect_board_rect(&image) {
                    Some(rect) => {
                        self.settings.board_rect = Some(rect);
                        self.detect_current();
                        self.set_status(format!(
                            "Auto-calibrated chess.com board (x={:.3} y={:.3} w={:.3} h={:.3}).",
                            rect.x, rect.y, rect.w, rect.h
                        ));
                        self.log(format!(
                            "auto-calibrated board rect x={:.3} y={:.3} w={:.3} h={:.3}",
                            rect.x, rect.y, rect.w, rect.h
                        ));
                    }
                    None => {
                        self.set_status(
                            "Auto-calibration could not find a flat-theme board. \
                             Use the manual drag calibration (wood/marble themes are textured).",
                        );
                    }
                }
            }
            Err(e) => self.set_status(format!("Capture failed: {e}")),
        }
    }

    fn build_preview(&mut self, ctx: &egui::Context, image: &ImageData) {
        let mut rgba = Vec::with_capacity(image.width * image.height * 4);
        for p in &image.pixels {
            rgba.extend_from_slice(&[p[0], p[1], p[2], 255]);
        }
        let color_image =
            egui::ColorImage::from_rgba_unmultiplied([image.width, image.height], &rgba);
        self.preview = Some(ctx.load_texture("capture", color_image, egui::TextureOptions::LINEAR));
    }

    fn detect_current(&mut self) {
        let (Some(image), Some(rect)) = (self.capture.clone(), self.settings.board_rect) else {
            return;
        };
        if !rect.is_valid() {
            return;
        }
        self.detected = detect::detect_board(&image, rect, self.settings.white_at_bottom);
        self.has_detection = true;
        self.fen = detect::fen_from_detection(&self.detected, self.settings.white_to_move);
    }

    fn ensure_engine(&mut self) -> Result<(), String> {
        if self.engine.is_some() {
            return Ok(());
        }
        let settings = self.settings.engine.clone();
        let mut engine = Engine::start(&settings)?;
        // Drain the banner lines that arrived during the handshake.
        while let Ok(ev) = engine.rx.try_recv() {
            if let EngineEvent::Status(line) = ev {
                if let Some(name) = line.strip_prefix("id name ") {
                    self.engine_name = name.trim().to_string();
                }
            }
        }
        self.engine = Some(engine);
        self.set_status(format!(
            "Engine started: {}",
            if self.engine_name.is_empty() {
                settings.path.clone()
            } else {
                self.engine_name.clone()
            }
        ));
        Ok(())
    }

    fn analyze_fen(&mut self, fen: String) {
        if let Err(e) = Board::from_fen(&fen) {
            self.set_status(format!("Invalid FEN: {e}"));
            return;
        }
        if let Err(e) = self.ensure_engine() {
            self.set_status(format!("Engine error: {e}"));
            self.log(format!("engine start failed: {e}"));
            return;
        }
        let settings = self.settings.engine.clone();
        match self.engine.as_mut().unwrap().analyze(&fen, &settings) {
            Ok(()) => {
                self.analyzing = true;
                self.info = None;
                self.best = None;
                self.last_analyzed_fen = fen.clone();
                self.set_status(format!("Analysing {fen} ..."));
            }
            Err(e) => self.set_status(format!("Analysis failed: {e}")),
        }
    }

    fn drain_engine(&mut self) {
        let events: Vec<EngineEvent> = match &mut self.engine {
            Some(engine) => engine.rx.try_iter().collect(),
            None => Vec::new(),
        };
        for event in events {
            match event {
                EngineEvent::Info(info) => self.info = Some(info),
                EngineEvent::BestMove { bestmove, ponder } => {
                    if let Some(engine) = &mut self.engine {
                        engine.mark_done();
                    }
                    self.analyzing = false;
                    let san = Board::from_fen(&self.last_analyzed_fen)
                        .ok()
                        .and_then(|board| board.uci_to_san(&bestmove).map(|(_, san)| san));
                    self.best = Some(BestResult {
                        uci: bestmove,
                        ponder,
                        san,
                    });
                }
                EngineEvent::Status(line) => {
                    if let Some(name) = line.strip_prefix("id name ") {
                        self.engine_name = name.trim().to_string();
                    }
                }
                EngineEvent::Error(e) => self.log(format!("engine error: {e}")),
            }
        }
    }

    /// Real-time scanner: capture on the configured interval, detect, and
    /// only commit a position once the same detection repeats
    /// `stable_frames` times (piece-move animations last ~200 ms, so a
    /// single frame can catch a piece half-way between squares).
    fn watch_tick(&mut self, ctx: &egui::Context) {
        if !self.watch {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(250));
        let interval = Duration::from_millis(self.settings.scan_interval_ms.max(200) as u64);
        if self.last_watch.elapsed() < interval {
            return;
        }
        self.last_watch = Instant::now();
        if self.settings.board_rect.is_none() {
            return;
        }
        let Some(hwnd) = self.selected_hwnd() else {
            return;
        };
        let Ok(image) = window::capture_window(hwnd) else {
            return;
        };
        self.build_preview(ctx, &image);
        self.capture = Some(image);
        self.scan_count += 1;
        self.last_scan = Instant::now();
        self.detect_current();
        if self.fen.is_empty() || !self.has_detection {
            return;
        }
        if self.fen == self.scan_candidate {
            self.candidate_count += 1;
        } else {
            self.scan_candidate = self.fen.clone();
            self.candidate_count = 1;
        }
        let stable = self.candidate_count >= self.settings.stable_frames.max(1);
        if !stable || self.fen == self.last_committed_fen {
            return;
        }
        // Commit the stable position. Infer whose turn it is from the move
        // that connects the previous committed position to this one.
        self.settings.white_to_move = infer_white_to_move(
            &self.last_committed_fen,
            &self.fen,
            self.settings.white_to_move,
        );
        self.fen = detect::fen_from_detection(&self.detected, self.settings.white_to_move);
        self.last_committed_fen = self.fen.clone();
        self.set_status(format!("Scanned: {}", self.fen));
        if !self.analyzing && self.fen != self.last_analyzed_fen {
            let fen = self.fen.clone();
            self.analyze_fen(fen);
        }
    }

    fn pointer_norm(&self, pointer: egui::Pos2) -> Option<(f32, f32)> {
        let rect = self.last_image_rect?;
        if rect.contains(pointer) {
            Some((
                ((pointer.x - rect.min.x) / rect.width()).clamp(0.0, 1.0),
                ((pointer.y - rect.min.y) / rect.height()).clamp(0.0, 1.0),
            ))
        } else {
            None
        }
    }

    fn board_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.heading("Board — from the window");
        ui.horizontal(|ui| {
            if ui.button("🔄 Refresh windows").clicked() {
                self.refresh_windows();
            }
            ui.label(format!("{} window(s)", self.windows.len()));
        });
        egui::ComboBox::from_id_source("window_picker")
            .selected_text(
                self.selected_window
                    .and_then(|i| self.windows.get(i))
                    .map(|w| w.title.as_str())
                    .unwrap_or("No window selected"),
            )
            .show_ui(ui, |ui| {
                for (i, w) in self.windows.iter().enumerate() {
                    if ui
                        .selectable_label(self.selected_window == Some(i), &w.title)
                        .clicked()
                    {
                        self.selected_window = Some(i);
                    }
                }
            });
        if ui.button("📸 Capture selected window").clicked() {
            self.capture_selected(ctx);
        }
        if ui.button("🎯 Auto-calibrate (chess.com)").clicked() {
            self.autocalibrate(ctx);
        }
        ui.label(
            "Auto-calibrate finds the board automatically on chess.com's flat \
             themes (brown/green/blue/purple). Otherwise drag a rectangle on \
             the preview over the 8×8 board (or use the calibration sliders).",
        );

        if let Some(texture) = self.preview.clone() {
            let Some(image) = self.capture.as_ref() else {
                return;
            };
            let display_height = 460.0 * image.height as f32 / image.width as f32;
            let img_resp = ui.add(
                egui::Image::new(egui::ImageSource::Texture(egui::load::SizedTexture::from(&texture)))
                    .fit_to_exact_size(egui::vec2(460.0, display_height)),
            );
            self.last_image_rect = Some(img_resp.rect);
            if img_resp.hovered() && ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary)) {
                if let Some(pos) = ui.input(|i| i.pointer.latest_pos()) {
                    if let Some(norm) = self.pointer_norm(pos) {
                        self.drag_start = Some(norm);
                    }
                }
            }
            if ui.input(|i| i.pointer.button_released(egui::PointerButton::Primary)) {
                if let Some(start) = self.drag_start.take() {
                    if let Some(pos) = ui.input(|i| i.pointer.latest_pos()) {
                    if let Some(end) = self.pointer_norm(pos) {
                        let rect = BoardRect {
                            x: start.0.min(end.0),
                            y: start.1.min(end.1),
                            w: (start.0 - end.0).abs(),
                            h: (start.1 - end.1).abs(),
                        };
                        if rect.is_valid() {
                            self.settings.board_rect = Some(rect);
                            self.detect_current();
                            self.set_status("Board calibrated. Detected position shown below.");
                            self.log(format!(
                                "calibrated board rect x={:.3} y={:.3} w={:.3} h={:.3}",
                                rect.x, rect.y, rect.w, rect.h
                            ));
                        }
                    }
                    }
                }
            }
            if let Some(rect) = self.settings.board_rect {
                let area = self.last_image_rect.unwrap();
                let overlay = egui::Rect::from_min_size(
                    area.min + egui::vec2(area.width() * rect.x, area.height() * rect.y),
                    egui::vec2(area.width() * rect.w, area.height() * rect.h),
                );
                ui.painter().rect(
                    overlay,
                    0.0,
                    egui::Color32::TRANSPARENT,
                    egui::Stroke::new(2.0, ACCENT),
                    egui::StrokeKind::Inside,
                );
            }
        }

        ui.separator();
        ui.heading("Calibration values");
        let mut rect = self.settings.board_rect.unwrap_or_default();
        let before = rect;
        ui.horizontal(|ui| {
            ui.label("X");
            ui.add(egui::Slider::new(&mut rect.x, 0.0..=1.0).step_by(0.005));
            ui.label("Y");
            ui.add(egui::Slider::new(&mut rect.y, 0.0..=1.0).step_by(0.005));
        });
        ui.horizontal(|ui| {
            ui.label("W");
            ui.add(egui::Slider::new(&mut rect.w, 0.05..=1.0).step_by(0.005));
            ui.label("H");
            ui.add(egui::Slider::new(&mut rect.h, 0.05..=1.0).step_by(0.005));
        });
        if rect != before && rect.is_valid() {
            self.settings.board_rect = Some(rect);
            self.detect_current();
        }

        ui.separator();
        ui.heading("Detected board");
        ui.label(
            "Click a square to cycle its piece (empty → white → black). \
             Amber outline = low-confidence detection — check it.",
        );
        self.board_grid(ui);
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.settings.white_at_bottom, "White at bottom");
            ui.checkbox(&mut self.settings.white_to_move, "White to move");
        });
        if ui.button("Use detected position").clicked() {
            if self.has_detection {
                self.fen = detect::fen_from_detection(&self.detected, self.settings.white_to_move);
            }
        }
        if ui.button("Re-detect from last capture").clicked() {
            self.detect_current();
            self.set_status("Re-detected from the last captured frame.");
        }
    }

    fn board_grid(&mut self, ui: &mut egui::Ui) {
        let size = egui::vec2(480.0, 480.0);
        let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
        let painter = ui.painter();
        let cell = rect.width() / 8.0;

        // Best-move arrow (drawn under the squares' letters, above fills).
        let mut arrow: Option<(egui::Pos2, egui::Pos2)> = None;
        if let Some(best) = &self.best {
            if best.uci != "(none)" {
                if let Ok(board) = Board::from_fen(&self.last_analyzed_fen) {
                    if let Some(mv) = board.find_move(&best.uci) {
                        let from = self.display_cell_pos(rect, cell, mv.from);
                        let to = self.display_cell_pos(rect, cell, mv.to);
                        arrow = Some((from, to));
                    }
                }
            }
        }

        for display_row in 0..8 {
            for display_col in 0..8 {
                let rank = if self.settings.white_at_bottom {
                    7 - display_row
                } else {
                    display_row
                };
                let file = if self.settings.white_at_bottom {
                    display_col
                } else {
                    7 - display_col
                };
                let square = chess::make_square(file, rank);
                let sq_rect = egui::Rect::from_min_size(
                    rect.min + egui::vec2(display_col as f32 * cell, display_row as f32 * cell),
                    egui::vec2(cell, cell),
                );
                let fill = if (file + rank) % 2 == 1 {
                    LIGHT_SQUARE
                } else {
                    DARK_SQUARE
                };
                painter.rect(
                    sq_rect,
                    0.0,
                    fill,
                    egui::Stroke::NONE,
                    egui::StrokeKind::Inside,
                );
                let detected = self.detected[square as usize];
                if let Some(piece) = detected.piece {
                    let label = piece
                        .kind
                        .san_letter()
                        .map(|c| c.to_string())
                        .unwrap_or_else(|| "P".to_string());
                    let center = sq_rect.center();
                    let font = egui::FontId::proportional(24.0);
                    if piece.color.is_white() {
                        painter.text(
                            center + egui::vec2(1.5, 1.5),
                            egui::Align2::CENTER_CENTER,
                            &label,
                            font.clone(),
                            egui::Color32::BLACK,
                        );
                        painter.text(
                            center,
                            egui::Align2::CENTER_CENTER,
                            &label,
                            font,
                            egui::Color32::WHITE,
                        );
                    } else {
                        painter.text(
                            center + egui::vec2(1.5, 1.5),
                            egui::Align2::CENTER_CENTER,
                            &label,
                            font.clone(),
                            egui::Color32::WHITE,
                        );
                        painter.text(
                            center,
                            egui::Align2::CENTER_CENTER,
                            &label,
                            font,
                            egui::Color32::from_rgb(20, 20, 20),
                        );
                    }
                }
                if detected.piece.is_some() && detected.confidence < 0.6 {
                    painter.rect(
                        sq_rect.shrink(2.0),
                        0.0,
                        egui::Color32::TRANSPARENT,
                        egui::Stroke::new(2.0, LOW_CONF),
                        egui::StrokeKind::Inside,
                    );
                }
            }
        }
        if let Some((from, to)) = arrow {
            painter.line(
                vec![from, to],
                egui::Stroke::new(4.0, egui::Color32::from_rgba_unmultiplied(255, 193, 7, 220)),
            );
            painter.circle_filled(to, 11.0, egui::Color32::from_rgba_unmultiplied(255, 193, 7, 180));
        }

        if resp.clicked() {
            if let Some(pos) = ui.input(|i| i.pointer.latest_pos()) {
                if rect.contains(pos) {
                    let display_col = ((pos.x - rect.min.x) / cell) as usize;
                    let display_row = ((pos.y - rect.min.y) / cell) as usize;
                    if display_col < 8 && display_row < 8 {
                        let rank = if self.settings.white_at_bottom {
                            7 - display_row as u8
                        } else {
                            display_row as u8
                        };
                        let file = if self.settings.white_at_bottom {
                            display_col as u8
                        } else {
                            7 - display_col as u8
                        };
                        let index = chess::make_square(file, rank) as usize;
                        self.detected[index] = DetectedSquare {
                            piece: next_piece_state(self.detected[index].piece),
                            confidence: 1.0,
                        };
                        self.has_detection = true;
                        self.fen =
                            detect::fen_from_detection(&self.detected, self.settings.white_to_move);
                    }
                }
            }
        }
    }

    fn display_cell_pos(&self, rect: egui::Rect, cell: f32, square: u8) -> egui::Pos2 {
        let rank = chess::rank_of(square) as usize;
        let file = chess::file_of(square) as usize;
        let display_row = if self.settings.white_at_bottom { 7 - rank } else { rank };
        let display_col = if self.settings.white_at_bottom { file } else { 7 - file };
        rect.min
            + egui::vec2(
                (display_col as f32 + 0.5) * cell,
                (display_row as f32 + 0.5) * cell,
            )
    }

    fn central_ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("Stockfish 19 — best move");
        ui.label(format!(
            "Engine: {}",
            if self.engine_name.is_empty() {
                "not started".to_string()
            } else {
                self.engine_name.clone()
            }
        ));
        ui.horizontal(|ui| {
            if ui.button("▶ Start / restart engine").clicked() {
                if let Some(engine) = self.engine.take() {
                    engine.quit();
                }
                match self.ensure_engine() {
                    Ok(()) => self.log("engine started".to_string()),
                    Err(e) => {
                        self.set_status(format!("Engine error: {e}"));
                        self.log(format!("engine start failed: {e}"));
                    }
                }
            }
            if ui.button("⏹ Stop analysis").clicked() {
                if let Some(engine) = &mut self.engine {
                    engine.stop();
                }
                self.analyzing = false;
            }
            ui.label(if self.analyzing { "● analysing…" } else { "○ idle" });
        });
        ui.label("Engine path (stockfish.exe next to Conquer.exe works):");
        ui.text_edit_singleline(&mut self.settings.engine.path);

        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Depth (0 = use move time)");
            ui.add(egui::Slider::new(&mut self.settings.engine.depth, 0..=40).step_by(1.0));
            ui.label("Move time (ms)");
            ui.add(egui::Slider::new(
                &mut self.settings.engine.movetime_ms,
                100..=10000,
            ).step_by(100.0));
        });
        ui.horizontal(|ui| {
            ui.label("Threads");
            ui.add(egui::Slider::new(&mut self.settings.engine.threads, 1..=32).step_by(1.0));
            ui.label("Hash (MB)");
            ui.add(egui::Slider::new(
                &mut self.settings.engine.hash_mb,
                16..=4096,
            ).step_by(16.0));
        });
        ui.checkbox(&mut self.watch, "Real-time scan: capture the window and analyse when the position changes");
        ui.horizontal(|ui| {
            ui.label("Scan interval (ms)");
            ui.add(egui::Slider::new(
                &mut self.settings.scan_interval_ms,
                200..=3000,
            ).step_by(100.0));
            ui.label("Stable frames");
            ui.add(egui::Slider::new(
                &mut self.settings.stable_frames,
                1..=4,
            ).step_by(1.0));
        });
        if self.watch {
            ui.label(format!(
                "Scanner: {} scan(s), last scan {} ms ago, stability {}/{}",
                self.scan_count,
                self.last_scan.elapsed().as_millis(),
                self.candidate_count.min(self.settings.stable_frames.max(1)),
                self.settings.stable_frames.max(1),
            ));
        }
        if ui.button("💾 Save settings").clicked() {
            match config::save(&self.settings) {
                Ok(()) => self.set_status("Settings saved."),
                Err(e) => self.set_status(format!("Could not save settings: {e}")),
            }
        }

        ui.separator();
        ui.heading("FEN");
        ui.text_edit_singleline(&mut self.fen);
        ui.horizontal(|ui| {
            if ui.add_enabled(!self.analyzing, egui::Button::new("Analyse this FEN")).clicked() {
                let fen = self.fen.trim().to_string();
                self.analyze_fen(fen);
            }
            if ui.button("Starting position").clicked() {
                self.fen = START_FEN.to_string();
            }
        });

        ui.separator();
        // Big best-move readout.
        let (best_label, best_sub) = match &self.best {
            Some(best) => (
                best.san
                    .clone()
                    .unwrap_or_else(|| best.uci.clone()),
                format!("UCI: {}  (for {})", best.uci, self.last_analyzed_fen),
            ),
            None => (
                if self.analyzing {
                    "thinking…".to_string()
                } else {
                    "—".to_string()
                },
                "Analyse a position to see the best move here.".to_string(),
            ),
        };
        ui.label(egui::RichText::new(best_label).size(42.0).strong());
        ui.label(best_sub);

        let (eval_label, white_fraction) = self.eval_display();
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(eval_label).size(20.0).strong());
            let (bar_rect, _) =
                ui.allocate_exact_size(egui::vec2(26.0, 150.0), egui::Sense::hover());
            let painter = ui.painter();
            painter.rect(
                bar_rect,
                0.0,
                egui::Color32::from_rgb(30, 30, 30),
                egui::Stroke::NONE,
                egui::StrokeKind::Inside,
            );
            let white_height = bar_rect.height() * white_fraction.clamp(0.0, 1.0);
            painter.rect(
                egui::Rect::from_min_size(
                    egui::pos2(bar_rect.min.x, bar_rect.max.y - white_height),
                    egui::vec2(bar_rect.width(), white_height),
                ),
                0.0,
                egui::Color32::WHITE,
                egui::Stroke::NONE,
                egui::StrokeKind::Inside,
            );
        });

        if let Some(info) = &self.info {
            ui.label(format!(
                "depth {}  nodes {}  nps {}  time {} ms",
                info.depth, info.nodes, info.nps, info.time_ms
            ));
            let sans = pv_sans(&self.last_analyzed_fen, &info.pv);
            if !sans.is_empty() {
                ui.label("Best line:");
                ui.label(egui::RichText::new(sans.join(" ")).monospace());
            }
        }

        ui.separator();
        ui.label(egui::RichText::new(&self.status).strong());
        egui::ScrollArea::vertical()
            .id_source("engine_log")
            .stick_to_bottom(true)
            .max_height(140.0)
            .show(ui, |ui| {
                for line in &self.log {
                    ui.label(egui::RichText::new(line).monospace().small());
                }
            });
    }

    fn eval_display(&self) -> (String, f32) {
        let Some(info) = &self.info else {
            return ("eval —".to_string(), 0.5);
        };
        let white_to_move = Board::from_fen(&self.last_analyzed_fen)
            .map(|b| b.turn.is_white())
            .unwrap_or(true);
        if let Some(mate) = info.mate {
            let white_mate = if white_to_move { mate } else { -mate };
            let label = if white_mate > 0 {
                format!("White mates in {white_mate}")
            } else if white_mate < 0 {
                format!("Black mates in {}", -white_mate)
            } else {
                "mate in 0".to_string()
            };
            let fraction = if white_mate > 0 { 1.0 } else { 0.0 };
            return (label, fraction);
        }
        if let Some(cp) = info.score_cp {
            let white_cp = if white_to_move { cp } else { -cp };
            let fraction = 0.5 + (white_cp as f32 / 2000.0).clamp(-0.5, 0.5);
            return (format!("eval {:+.2}", white_cp as f32 / 100.0), fraction);
        }
        ("eval —".to_string(), 0.5)
    }
}

fn next_piece_state(current: Option<Piece>) -> Option<Piece> {
    let states: [Option<Piece>; 13] = [
        None,
        Some(Piece { color: Color::White, kind: Kind::Pawn }),
        Some(Piece { color: Color::White, kind: Kind::Knight }),
        Some(Piece { color: Color::White, kind: Kind::Bishop }),
        Some(Piece { color: Color::White, kind: Kind::Rook }),
        Some(Piece { color: Color::White, kind: Kind::Queen }),
        Some(Piece { color: Color::White, kind: Kind::King }),
        Some(Piece { color: Color::Black, kind: Kind::Pawn }),
        Some(Piece { color: Color::Black, kind: Kind::Knight }),
        Some(Piece { color: Color::Black, kind: Kind::Bishop }),
        Some(Piece { color: Color::Black, kind: Kind::Rook }),
        Some(Piece { color: Color::Black, kind: Kind::Queen }),
        Some(Piece { color: Color::Black, kind: Kind::King }),
    ];
    let index = states.iter().position(|s| *s == current).unwrap_or(0);
    states[(index + 1) % states.len()]
}

/// Work out whose turn it is in `current` by finding the legal move from
/// `previous` that produces it. Falls back to `fallback` when the previous
/// position is unknown or the two positions are not one move apart.
fn infer_white_to_move(previous: &str, current: &str, fallback: bool) -> bool {
    if previous.is_empty() {
        return fallback;
    }
    let (Some(prev), Some(cur)) = (Board::from_fen(previous).ok(), Board::from_fen(current).ok())
    else {
        return fallback;
    };
    match prev.find_move_to(&cur) {
        Some(mv) => prev
            .piece_at(mv.from)
            .map(|piece| piece.color.opposite().is_white())
            .unwrap_or(fallback),
        None => fallback,
    }
}

/// Convert a UCI principal variation into SAN by walking the moves.
fn pv_sans(fen: &str, pv: &[String]) -> Vec<String> {
    let mut board = match Board::from_fen(fen) {
        Ok(b) => b,
        Err(_) => return Vec::new(),
    };
    let mut out = Vec::new();
    for uci in pv {
        match board.uci_to_san(uci) {
            Some((mv, san)) => {
                out.push(san);
                board.apply(mv);
            }
            None => break,
        }
    }
    out
}

impl eframe::App for ConquerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.settings.watch = self.watch;
        self.drain_engine();
        self.watch_tick(ctx);

        egui::SidePanel::left("board_panel")
            .resizable(true)
            .default_width(540.0)
            .show(ctx, |ui| {
                self.board_ui(ui, ctx);
            });
        egui::CentralPanel::default().show(ctx, |ui| {
            self.central_ui(ui);
        });
    }
}
