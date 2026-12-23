//! UCI client for Stockfish (19 or any compatible build).
//!
//! Spawns `stockfish.exe`, performs the `uci`/`isready` handshake, then
//! answers `position fen ...` + `go depth|movetime` requests. Engine output
//! is parsed on a reader thread and forwarded over an `mpsc` channel so the
//! GUI never blocks waiting for the engine.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct EngineSettings {
    pub path: String,
    pub threads: u32,
    pub hash_mb: u32,
    pub depth: u32,
    pub movetime_ms: u32,
}

impl Default for EngineSettings {
    fn default() -> Self {
        Self {
            path: "stockfish.exe".to_string(),
            threads: 2,
            hash_mb: 256,
            depth: 0, // 0 => use movetime
            movetime_ms: 2000,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct InfoLine {
    pub depth: u32,
    pub score_cp: Option<i32>,
    pub mate: Option<i32>,
    pub pv: Vec<String>,
    pub nodes: u64,
    pub nps: u64,
    pub time_ms: u64,
}

#[derive(Clone, Debug)]
pub enum EngineEvent {
    Info(InfoLine),
    BestMove {
        bestmove: String,
        ponder: Option<String>,
    },
    /// Any other engine line (e.g. `id name Stockfish 19`).
    Status(String),
    Error(String),
}

pub struct Engine {
    stdin: ChildStdin,
    child: Child,
    tx: Sender<EngineEvent>,
    pub rx: Receiver<EngineEvent>,
    analyzing: bool,
}

impl Engine {
    pub fn start(settings: &EngineSettings) -> Result<Engine, String> {
        let mut child = Command::new(&settings.path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| {
                format!(
                    "could not start '{}': {e}. Put stockfish.exe next to Conquer.exe or set the engine path.",
                    settings.path
                )
            })?;
        let stdin = child.stdin.take().ok_or("failed to open engine stdin")?;
        let stdout = child.stdout.take().ok_or("failed to open engine stdout")?;
        let (tx, rx) = mpsc::channel();

        // Reader thread: forward parsed events to the GUI.
        let event_tx = tx.clone();
        std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                match line {
                    Ok(line) => {
                        let line = line.trim().to_string();
                        if line.is_empty() {
                            continue;
                        }
                        if let Some(info) = parse_info_line(&line) {
                            let _ = event_tx.send(EngineEvent::Info(info));
                        } else if line.starts_with("bestmove") {
                            if let Some((bestmove, ponder)) = parse_bestmove(&line) {
                                let _ = event_tx.send(EngineEvent::BestMove { bestmove, ponder });
                            }
                        } else {
                            let _ = event_tx.send(EngineEvent::Status(line));
                        }
                    }
                    Err(_) => break,
                }
            }
        });

        let mut engine = Engine {
            stdin,
            child,
            tx,
            rx,
            analyzing: false,
        };
        engine.send("uci")?;
        engine.wait_for(|line| line == "uciok", Duration::from_secs(15))?;
        engine.set_option("Threads", &settings.threads.to_string())?;
        engine.set_option("Hash", &settings.hash_mb.to_string())?;
        engine.set_option("MultiPV", "1")?;
        engine.send("isready")?;
        engine.wait_for(|line| line == "readyok", Duration::from_secs(15))?;
        Ok(engine)
    }

    fn send(&mut self, line: &str) -> Result<(), String> {
        self.stdin
            .write_all(line.as_bytes())
            .and_then(|_| self.stdin.write_all(b"\n"))
            .and_then(|_| self.stdin.flush())
            .map_err(|e| format!("failed to write to engine: {e}"))
    }

    fn set_option(&mut self, name: &str, value: &str) -> Result<(), String> {
        self.send(&format!("setoption name {name} value {value}"))
    }

    /// Drain events until a line satisfying `pred` arrives (or timeout).
    fn wait_for<F: Fn(&str) -> bool>(&mut self, pred: F, timeout: Duration) -> Result<(), String> {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                return Err("timed out waiting for engine".to_string());
            }
            match self.rx.recv_timeout(remaining) {
                Ok(EngineEvent::Status(line)) => {
                    if pred(&line) {
                        return Ok(());
                    }
                }
                Ok(_) => {}
                Err(_) => return Err("timed out waiting for engine".to_string()),
            }
        }
    }

    pub fn analyze(&mut self, fen: &str, settings: &EngineSettings) -> Result<(), String> {
        if self.analyzing {
            return Err("engine is already analysing".to_string());
        }
        self.send(&format!("position fen {fen}"))?;
        if settings.depth > 0 {
            self.send(&format!("go depth {}", settings.depth))?;
        } else {
            self.send(&format!("go movetime {}", settings.movetime_ms))?;
        }
        self.analyzing = true;
        Ok(())
    }

    pub fn stop(&mut self) {
        if self.analyzing {
            let _ = self.send("stop");
            // Give the engine a moment to answer; the event will arrive via rx.
            let _ = self.rx.recv_timeout(Duration::from_secs(2));
            self.analyzing = false;
        }
    }

    pub fn is_analyzing(&self) -> bool {
        self.analyzing
    }

    /// Mark analysis finished once a `bestmove` event has been consumed.
    pub fn mark_done(&mut self) {
        self.analyzing = false;
    }

    pub fn quit(mut self) {
        let _ = self.send("stop");
        let _ = self.send("quit");
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.stdin.write_all(b"quit\n");
        let _ = self.child.kill();
    }
}

/// Parse an `info` line, e.g.
/// `info depth 24 seldepth 41 score cp 35 nodes 1234567 nps 800000 time 1500 pv e2e4 e7e5 ...`
pub fn parse_info_line(line: &str) -> Option<InfoLine> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    if tokens.first() != Some(&"info") {
        return None;
    }
    let mut info = InfoLine::default();
    let mut i = 1;
    while i < tokens.len() {
        match tokens[i] {
            "depth" => {
                info.depth = tokens.get(i + 1)?.parse().ok()?;
                i += 2;
            }
            "score" => {
                // Note: `.parse().ok()?` here would infer the wrong target
                // type (the field is Option<i32>), so parse explicitly.
                match tokens.get(i + 1) {
                    Some(&"cp") => info.score_cp = tokens.get(i + 2).and_then(|v| v.parse().ok()),
                    Some(&"mate") => info.mate = tokens.get(i + 2).and_then(|v| v.parse().ok()),
                    _ => return None,
                }
                i += 3;
            }
            "nodes" => {
                info.nodes = tokens.get(i + 1)?.parse().unwrap_or(0);
                i += 2;
            }
            "nps" => {
                info.nps = tokens.get(i + 1)?.parse().unwrap_or(0);
                i += 2;
            }
            "time" => {
                info.time_ms = tokens.get(i + 1)?.parse().unwrap_or(0);
                i += 2;
            }
            "pv" => {
                info.pv = tokens[i + 1..].iter().map(|t| t.to_string()).collect();
                break;
            }
            _ => i += 1,
        }
    }
    if info.depth == 0 && info.pv.is_empty() {
        None
    } else {
        Some(info)
    }
}

pub fn parse_bestmove(line: &str) -> Option<(String, Option<String>)> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    if tokens.len() < 2 || tokens[0] != "bestmove" {
        return None;
    }
    let ponder = if tokens.len() >= 4 && tokens[2] == "ponder" {
        Some(tokens[3].to_string())
    } else {
        None
    };
    Some((tokens[1].to_string(), ponder))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cp_info_line() {
        let info = parse_info_line(
            "info depth 18 seldepth 30 score cp 42 nodes 100000 nps 500000 time 200 pv e2e4 e7e5 g1f3",
        )
        .unwrap();
        assert_eq!(info.depth, 18);
        assert_eq!(info.score_cp, Some(42));
        assert_eq!(info.mate, None);
        assert_eq!(info.pv, vec!["e2e4", "e7e5", "g1f3"]);
        assert_eq!(info.time_ms, 200);
    }

    #[test]
    fn parses_mate_info_line() {
        let info = parse_info_line("info depth 12 score mate -3 pv ...").unwrap();
        // pv token ".." is just a placeholder here; real engines send moves.
        assert_eq!(info.mate, Some(-3));
        assert_eq!(info.score_cp, None);
    }

    #[test]
    fn ignores_non_info_lines() {
        assert!(parse_info_line("uciok").is_none());
        assert!(parse_info_line("info string hello").is_none());
    }

    #[test]
    fn parses_bestmove_with_ponder() {
        let (best, ponder) = parse_bestmove("bestmove e2e4 ponder e7e5").unwrap();
        assert_eq!(best, "e2e4");
        assert_eq!(ponder.as_deref(), Some("e7e5"));
        let (best, ponder) = parse_bestmove("bestmove (none)").unwrap();
        assert_eq!(best, "(none)");
        assert_eq!(ponder, None);
    }
}
