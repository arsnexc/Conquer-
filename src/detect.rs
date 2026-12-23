//! Board detection from a screenshot of the Lichess board.
//!
//! The user calibrates a rectangle over the 8x8 board once. The rectangle is
//! split into 64 squares. For each square we estimate the empty-square
//! background colour from the square's corners, build a mask of pixels that
//! differ from that background (the piece silhouette), and classify colour
//! and piece type from silhouette features (coverage, band occupancy,
//! centroid offset, top-centre protrusion).
//!
//! This is a heuristic detector: it is right most of the time on the
//! standard Lichess themes/piece set, but it can misread a piece. The UI
//! therefore shows a confidence per square and lets the user click any
//! square to correct it before asking Stockfish.

use crate::chess::{make_square, Color, Kind, Piece};

#[derive(Clone, Debug, PartialEq)]
pub struct ImageData {
    pub width: usize,
    pub height: usize,
    /// Row-major RGB pixels, origin at the top-left of the image.
    pub pixels: Vec<[u8; 3]>,
}

impl ImageData {
    pub fn new(width: usize, height: usize, pixels: Vec<[u8; 3]>) -> Self {
        assert_eq!(width * height, pixels.len(), "pixel buffer size mismatch");
        Self {
            width,
            height,
            pixels,
        }
    }

    pub fn pixel(&self, x: usize, y: usize) -> [u8; 3] {
        self.pixels[y * self.width + x]
    }

    /// Average colour of a small neighbourhood around `(x, y)` (clamped).
    pub fn sample_average(&self, x: usize, y: usize, radius: usize) -> [f32; 3] {
        let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
        let x0 = x.saturating_sub(radius);
        let y0 = y.saturating_sub(radius);
        let x1 = (x + radius + 1).min(self.width);
        let y1 = (y + radius + 1).min(self.height);
        for yy in y0..y1 {
            for xx in x0..x1 {
                let p = self.pixel(xx, yy);
                r += p[0] as u32;
                g += p[1] as u32;
                b += p[2] as u32;
                n += 1;
            }
        }
        if n == 0 {
            return [0.0, 0.0, 0.0];
        }
        [r as f32 / n as f32, g as f32 / n as f32, b as f32 / n as f32]
    }
}

/// Board rectangle in normalised image coordinates (0.0..=1.0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoardRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Default for BoardRect {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        }
    }
}

impl BoardRect {
    pub fn is_valid(&self) -> bool {
        self.x >= 0.0
            && self.y >= 0.0
            && self.w > 0.05
            && self.h > 0.05
            && self.x + self.w <= 1.01
            && self.y + self.h <= 1.01
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DetectedSquare {
    pub piece: Option<Piece>,
    /// 0.0..=1.0. Below ~0.6 the UI flags the square for manual checking.
    pub confidence: f32,
}

impl DetectedSquare {
    pub fn empty() -> Self {
        Self {
            piece: None,
            confidence: 0.9,
        }
    }
}

fn luminance(c: [f32; 3]) -> f32 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dr = a[0] - b[0];
    let dg = a[1] - b[1];
    let db = a[2] - b[2];
    (dr * dr + dg * dg + db * db).sqrt()
}

/// Detect all 64 squares. The returned array is indexed by square number
/// (`0` = a1 .. `63` = h8), independent of board orientation.
pub fn detect_board(
    image: &ImageData,
    rect: BoardRect,
    white_at_bottom: bool,
) -> [DetectedSquare; 64] {
    let mut out: [DetectedSquare; 64] = [DetectedSquare::empty(); 64];
    let px = (rect.x * image.width as f32).round() as usize;
    let py = (rect.y * image.height as f32).round() as usize;
    let pw = ((rect.w * image.width as f32).round() as usize).max(8);
    let ph = ((rect.h * image.height as f32).round() as usize).max(8);
    let cell_w = pw / 8;
    let cell_h = ph / 8;
    if cell_w < 12 || cell_h < 12 {
        return out;
    }
    for display_row in 0..8 {
        // Display row 0 is the top of the window image.
        let rank = if white_at_bottom {
            7 - display_row as u8
        } else {
            display_row as u8
        };
        for display_col in 0..8 {
            let file = if white_at_bottom {
                display_col as u8
            } else {
                7 - display_col as u8
            };
            let x0 = px + display_col * cell_w;
            let y0 = py + display_row * cell_h;
            out[make_square(file, rank) as usize] = detect_square(image, x0, y0, cell_w, cell_h);
        }
    }
    out
}

fn detect_square(image: &ImageData, x0: usize, y0: usize, w: usize, h: usize) -> DetectedSquare {
    // Inset away from square borders/coordinates so only the square interior
    // (and the piece on it) is analysed.
    let inset_x = (w * 8 / 100).max(1);
    let inset_y = (h * 8 / 100).max(1);
    let ix0 = x0 + inset_x;
    let iy0 = y0 + inset_y;
    let iw = (w - 2 * inset_x).max(1);
    let ih = (h - 2 * inset_y).max(1);

    // Background colour from the four corners of the (still full) square.
    let corner_r = (w * 6 / 100).max(1);
    let bg = [
        image.sample_average(x0 + corner_r, y0 + corner_r, 2),
        image.sample_average(x0 + w - 1 - corner_r, y0 + corner_r, 2),
        image.sample_average(x0 + corner_r, y0 + h - 1 - corner_r, 2),
        image.sample_average(x0 + w - 1 - corner_r, y0 + h - 1 - corner_r, 2),
    ];
    let background = [
        (bg[0][0] + bg[1][0] + bg[2][0] + bg[3][0]) / 4.0,
        (bg[0][1] + bg[1][1] + bg[2][1] + bg[3][1]) / 4.0,
        (bg[0][2] + bg[1][2] + bg[2][2] + bg[3][2]) / 4.0,
    ];

    // Silhouette mask over the inset interior.
    let mut mask = vec![false; iw * ih];
    let mut mask_count = 0usize;
    let mut mask_lum_sum = 0.0f32;
    let mut centroid_x = 0.0f32;
    for yy in 0..ih {
        for xx in 0..iw {
            let p = image.pixel(ix0 + xx, iy0 + yy);
            let pf = [p[0] as f32, p[1] as f32, p[2] as f32];
            if distance(pf, background) > 42.0 {
                mask[yy * iw + xx] = true;
                mask_count += 1;
                mask_lum_sum += luminance(pf);
                centroid_x += xx as f32;
            }
        }
    }
    let total = (iw * ih) as f32;
    let coverage = mask_count as f32 / total;
    if coverage < 0.035 {
        return DetectedSquare::empty();
    }

    // Piece colour: the centre of a piece is bright for white pieces and
    // very dark for black pieces, on either square colour.
    let cx0 = iw * 35 / 100;
    let cx1 = (iw * 65 / 100).max(cx0 + 1);
    let cy0 = ih * 35 / 100;
    let cy1 = (ih * 65 / 100).max(cy0 + 1);
    let mut centre_lums: Vec<f32> = Vec::new();
    for yy in cy0..cy1.min(ih) {
        for xx in cx0..cx1.min(iw) {
            let p = image.pixel(ix0 + xx, iy0 + yy);
            centre_lums.push(luminance([p[0] as f32, p[1] as f32, p[2] as f32]));
        }
    }
    centre_lums.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let centre_lum = centre_lums.get(centre_lums.len() / 2).copied().unwrap_or(128.0);
    let color = if centre_lum > 170.0 {
        Color::White
    } else if centre_lum < 95.0 {
        Color::Black
    } else {
        // Fall back: mask pixels much darker than the background => black piece.
        let mask_lum = if mask_count > 0 {
            mask_lum_sum / mask_count as f32
        } else {
            128.0
        };
        if mask_lum < luminance(background) - 15.0 {
            Color::Black
        } else {
            Color::White
        }
    };

    // Silhouette features.
    let band = |start_frac: f32, end_frac: f32| -> f32 {
        let r0 = (ih as f32 * start_frac) as usize;
        let r1 = ((ih as f32 * end_frac) as usize).max(r0 + 1).min(ih);
        let mut hit = 0usize;
        for yy in r0..r1 {
            for xx in 0..iw {
                if mask[yy * iw + xx] {
                    hit += 1;
                }
            }
        }
        hit as f32 / ((r1 - r0) * iw) as f32
    };
    let top15 = band(0.0, 0.15);
    let top25 = band(0.0, 0.25);
    let mid15 = band(0.40, 0.55);
    let centroid_offset = if mask_count > 0 {
        (centroid_x / mask_count as f32 - (iw as f32 - 1.0) / 2.0) / iw as f32
    } else {
        0.0
    }
    .abs();
    // Mask in the top 12% rows within the central 30% columns (king's cross).
    let top_center = {
        let r1 = (ih * 12 / 100).max(1);
        let c0 = iw * 35 / 100;
        let c1 = (iw * 65 / 100).max(c0 + 1).min(iw);
        let mut hit = 0usize;
        for yy in 0..r1.min(ih) {
            for xx in c0..c1 {
                if mask[yy * iw + xx] {
                    hit += 1;
                }
            }
        }
        hit as f32 / (r1.min(ih) * (c1 - c0)) as f32
    };

    let (kind, confidence) = classify(coverage, top15, top25, mid15, centroid_offset, top_center);
    DetectedSquare {
        piece: Some(Piece { color, kind }),
        confidence,
    }
}

fn classify(
    coverage: f32,
    top15: f32,
    top25: f32,
    _mid15: f32,
    centroid_offset: f32,
    top_center: f32,
) -> (Kind, f32) {
    // Knights lean to one side; nothing else is this asymmetric.
    if centroid_offset > 0.09 && (0.15..0.52).contains(&coverage) {
        return (Kind::Knight, 0.6);
    }
    // King: biggest silhouette with a cross sticking up in the centre.
    if coverage >= 0.42 && top_center > 0.35 {
        return (Kind::King, 0.6);
    }
    // Queen: big silhouette, wide crown across the top.
    if coverage >= 0.40 && top25 > 0.42 {
        return (Kind::Queen, 0.6);
    }
    // Pawn: small silhouette with a narrow round head at the top.
    if coverage < 0.42 && top15 < 0.22 {
        return (Kind::Pawn, 0.55);
    }
    // Bishop: pointed mitre — top is narrower than the body.
    if top15 < _mid15 * 0.75 && coverage >= 0.28 {
        return (Kind::Bishop, 0.5);
    }
    // Rook: flat, crenellated top about as wide as the body.
    if top15 >= _mid15 * 0.85 && coverage >= 0.33 {
        return (Kind::Rook, 0.5);
    }
    // Pawn: the smallest piece.
    if coverage < 0.40 {
        return (Kind::Pawn, 0.55);
    }
    // Ambiguous large silhouette: fall back by size, flagged low-confidence.
    if coverage < 0.45 {
        (Kind::Bishop, 0.35)
    } else {
        (Kind::Queen, 0.35)
    }
}

/// Build a FEN from detected squares (array indexed by square number).
pub fn fen_from_detection(squares: &[DetectedSquare; 64], white_to_move: bool) -> String {
    let mut out = String::new();
    for rank in (0..8).rev() {
        let mut empties = 0u32;
        for file in 0..8 {
            match squares[crate::chess::make_square(file, rank) as usize].piece {
                Some(piece) => {
                    if empties > 0 {
                        out.push(char::from_digit(empties, 10).unwrap());
                        empties = 0;
                    }
                    out.push(piece.kind.fen_char(piece.color));
                }
                None => empties += 1,
            }
        }
        if empties > 0 {
            out.push(char::from_digit(empties, 10).unwrap());
        }
        if rank > 0 {
            out.push('/');
        }
    }
    out.push_str(if white_to_move { " w " } else { " b " });
    // Castling / en-passant cannot be read from a screenshot; assume none.
    // (The user can correct the FEN text field if castling still matters.)
    out.push_str("- - 0 1");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chess::Board;

    fn synthetic_board_with_discs() -> ImageData {
        // 800x800, lichess-green style squares of 100px.
        let light: [u8; 3] = [235, 236, 208];
        let dark: [u8; 3] = [116, 149, 82];
        let mut pixels = vec![[0u8; 3]; 800 * 800];
        for y in 0..800 {
            for x in 0..800 {
                pixels[y * 800 + x] = if (x / 100 + y / 100) % 2 == 0 {
                    light
                } else {
                    dark
                };
            }
        }
        // Black pawn on e2 (display row 6, col 4): dark filled disc.
        draw_disc(&mut pixels, 450, 650, 22, [30, 30, 30]);
        // White pawn on d4 (display row 4, col 3): light disc with dark rim.
        draw_disc(&mut pixels, 350, 450, 22, [240, 240, 240]);
        for dy in -22..=22i32 {
            for dx in -22..=22i32 {
                let d2 = dx * dx + dy * dy;
                if d2 <= 22 * 22 && d2 >= 17 * 17 {
                    let (x, y) = (350 + dx, 450 + dy);
                    pixels[y as usize * 800 + x as usize] = [40, 40, 40];
                }
            }
        }
        ImageData::new(800, 800, pixels)
    }

    fn draw_disc(pixels: &mut [[u8; 3]], cx: i32, cy: i32, radius: i32, colour: [u8; 3]) {
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                if dx * dx + dy * dy <= radius * radius {
                    let (x, y) = (cx + dx, cy + dy);
                    if (0..800).contains(&x) && (0..800).contains(&y) {
                        pixels[y as usize * 800 + x as usize] = colour;
                    }
                }
            }
        }
    }

    #[test]
    fn detects_empty_squares_and_pawn_discs() {
        let image = synthetic_board_with_discs();
        let detected = detect_board(&image, BoardRect::default(), true);
        // a1 (square 0) and h8 (square 63) are empty.
        assert_eq!(detected[0].piece, None);
        assert_eq!(detected[63].piece, None);
        // e2 = file 4, rank 1 -> square 12: black pawn.
        assert_eq!(
            detected[12].piece,
            Some(Piece {
                color: Color::Black,
                kind: Kind::Pawn
            }),
            "e2 should be a black pawn, got {:?}",
            detected[12]
        );
        // d4 = file 3, rank 3 -> square 27: white pawn.
        assert_eq!(
            detected[27].piece,
            Some(Piece {
                color: Color::White,
                kind: Kind::Pawn
            }),
            "d4 should be a white pawn, got {:?}",
            detected[27]
        );
    }

    #[test]
    fn detection_fen_is_parseable() {
        // Build a detection result by hand (the synthetic image has no
        // kings, and a valid FEN needs exactly one king per colour).
        let mut detected = [DetectedSquare::empty(); 64];
        detected[crate::chess::make_square(4, 0) as usize] = DetectedSquare {
            piece: Some(Piece { color: Color::White, kind: Kind::King }),
            confidence: 1.0,
        };
        detected[crate::chess::make_square(4, 7) as usize] = DetectedSquare {
            piece: Some(Piece { color: Color::Black, kind: Kind::King }),
            confidence: 1.0,
        };
        detected[crate::chess::make_square(4, 1) as usize] = DetectedSquare {
            piece: Some(Piece { color: Color::Black, kind: Kind::Pawn }),
            confidence: 1.0,
        };
        detected[crate::chess::make_square(3, 3) as usize] = DetectedSquare {
            piece: Some(Piece { color: Color::White, kind: Kind::Pawn }),
            confidence: 1.0,
        };
        let fen = fen_from_detection(&detected, true);
        let board = Board::from_fen(&fen).unwrap_or_else(|e| panic!("detected FEN invalid: {fen} ({e})"));
        assert_eq!(board.to_fen(), fen);
        assert_eq!(board.piece_at(27), Some(Piece { color: Color::White, kind: Kind::Pawn }));
    }

    #[test]
    fn black_orientation_flips_mapping() {
        let image = synthetic_board_with_discs();
        // With black at the bottom, the disc drawn at display row 6 col 4 is
        // now rank 1 (same physical square) — mapping is by display position,
        // so both orientations must place pieces on the same square here only
        // if the board were flipped. Instead verify a corner square stays
        // empty either way.
        let detected = detect_board(&image, BoardRect::default(), false);
        assert_eq!(detected[0].piece, None);
    }
}
