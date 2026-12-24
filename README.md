# Conquer — Chess.com / Lichess Window Analyzer

A small Rust desktop app that watches a **chess.com (or Lichess) game window
on your screen** and tells you the **best move** using **Stockfish 19**.

> No chess.com/Lichess API, no browser extension, no account. Conquer
> screenshots the game window, detects the board position from the pixels,
> and asks Stockfish for the best move.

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

> Conquer is a **windowed app, not a command-line program**. Double-click
> **`Conquer.exe`** (never `stockfish.exe` — that's the chess engine it
> talks to automatically). A 1080×740 window should open. If you see an
> empty black console window instead of the app, you're running an old
> build — grab the latest artifact. If the window never appears, check
> for a `conquer-error.txt` file next to the exe. If there is also a
> `conquer-started.txt`, the program started but its window could not be
> created — send the error text here.

> **Windows SmartScreen blocks unsigned downloads:** if nothing happens at
> all, right-click `Conquer.exe` → **Properties** → tick **Unblock** → **OK**,
> then double-click again. (Windows Defender may also quarantine an unsigned
> exe on first run — check the quarantine list if it still won't start.)

1. Open a **chess.com** game in Chrome / Edge / Firefox and keep the board
   visible. (Lichess games work the same way.)
2. Double-click `Conquer.exe`.
3. **Refresh windows** → select the chess.com window → **🎯 Auto-calibrate
   (chess.com)**. This finds the board automatically on chess.com's flat
   themes (brown/green/blue/purple). If your theme is textured (wood/marble),
   use **Capture** and **drag a rectangle** over the 8×8 board instead.
   (The calibration sliders do the same thing numerically.)
4. Tick **Real-time scan** — the app captures every 600 ms (adjustable) and
   only commits a position once it repeats for 2 consecutive frames, so
   piece-move animations don't produce phantom positions. Whose turn it is
   is inferred automatically from the move that connects the last position
   to the new one.
5. Check the detected board. **Click any square** to fix a wrong piece
   (empty → white → black); amber outlines mark low-confidence guesses.
6. **Analyse this FEN** — or tick **Watch window** and Conquer re-captures
   every 2 seconds and re-analyses whenever the position changes.

The big readout shows the best move in SAN (e.g. `Nf3`), the UCI move, the
evaluation bar, and Stockfish's principal variation. The arrow on the board
shows the best move. You can also type any FEN by hand to analyse it.

## How it works

- `src/window.rs` — Win32 `EnumWindows` + `BitBlt`/`GetDIBits` capture of
  the browser window's client area (chess.com tabs are auto-selected).
- `src/detect.rs` — `autodetect_board_rect` finds the board from flat theme
  colours; otherwise the calibrated rectangle is split into 64 squares,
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
- The game board must not be covered by another window, and the app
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
- Board detection is designed around the default chess.com (Neo-style)
  and Lichess (cburnett-style) piece sets. This project is not affiliated
  with chess.com or Lichess.
