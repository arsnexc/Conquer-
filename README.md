# Conquer — Lichess Window Analyzer

A small Rust desktop app that watches the **Lichess game window on your
screen** and tells you the **best move** using **Stockfish 19**.

> No Lichess API, no browser extension, no account. Conquer screenshott​s
> the Lichess window, detects the board position from the pixels, and asks
> Stockfish for the best move.

## Download the .exe

1. Go to the **Actions** tab of this repository.
2. Open the latest **Build Windows EXE** run.
3. Download the `Conquer-windows-x86_64` artifact and unzip it.
   (On tagged releases the same zip is attached to the GitHub Release.)

The zip contains `Conquer.exe` **and** `stockfish.exe` (Stockfish 19,
downloaded from the official
[Stockfish releases](https://github.com/official-stockfish/Stockfish/releases/tag/sf_19)
by GitHub Actions). Windows SmartScreen may warn the first time — click
"Run anyway"; the code is unsigned.

## How to use

1. Open a Lichess game in Chrome / Edge / Firefox and keep the board visible.
2. Run `Conquer.exe`.
3. **Refresh windows** → select the Lichess window → **Capture selected window**.
4. **Drag a rectangle** on the preview over the 8×8 board. (The calibration
   sliders do the same thing numerically.)
5. Check the detected board. **Click any square** to fix a wrong piece
   (empty → white → black); amber outlines mark low-confidence guesses.
6. **Analyse this FEN** — or tick **Watch window** and Conquer re-captures
   every 2 seconds and re-analyses whenever the position changes.

The big readout shows the best move in SAN (e.g. `Nf3`), the UCI move, the
evaluation bar, and Stockfish's principal variation. The arrow on the board
shows the best move. You can also type any FEN by hand to analyse it.

## How it works

- `src/window.rs` — Win32 `EnumWindows` + `BitBlt`/`GetDIBits` capture of
  the Lichess window's client area.
- `src/detect.rs` — splits the calibrated rectangle into 64 squares,
  estimates each square's background from its corners, builds a piece
  silhouette mask, and classifies piece colour/type from silhouette
  features. Works with any Lichess theme (brown/green/blue) and the default
  piece set.
- `src/uci.rs` — UCI client: spawns `stockfish.exe`, handshakes
  (`uci`/`isready`), then `position fen …` + `go depth|movetime`.
- `src/chess.rs` — FEN, legal move generation and SAN conversion, so the
  engine's `e2e4` becomes `e4` and `Qh4#` stays a checkmate.
- `src/app.rs` — the egui GUI.

## Honest limitations

- Piece detection is heuristic (silhouette features), not a neural net.
  It is usually right on the default Lichess board, but pieces can be
  misread — that's why every square is clickable for correction and
  low-confidence squares are flagged.
- Castling rights and en-passant squares cannot be read from pixels, so
  detected FENs use `- -`. Stockfish still analyses the position; the
  castling-rights nuance only matters for castling itself.
- The Lichess board must not be covered by another window, and the app
  runs on Windows (capture is Win32). FEN analysis works on any platform.

## Build from source

```sh
cargo test          # unit tests (chess, detection, UCI parsing)
cargo build --release   # Windows: produces target/release/conquer.exe
```

GitHub Actions (`.github/workflows/build-windows.yml`) does exactly this on
`windows-latest`, bundles Stockfish 19 via `scripts/download-stockfish.ps1`,
and uploads `Conquer-windows-x86_64.zip`.

## Credits

- Engine: [Stockfish 19](https://github.com/official-stockfish/Stockfish)
  (GPL-3.0).
- Board detection is designed around Lichess' default (cburnett-style)
  piece set. This project is not affiliated with Lichess.
