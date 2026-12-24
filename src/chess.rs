//! Minimal chess core: FEN parsing, legal move generation and SAN.
//!
//! Square numbering: `0` is a1, `7` is h1, `56` is a8, `63` is h8.
//! File = `sq % 8`, rank index = `sq / 8` (0 = rank 1, 7 = rank 8).

use std::fmt;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Color {
    White,
    Black,
}

impl Color {
    pub fn opposite(self) -> Color {
        match self {
            Color::White => Color::Black,
            Color::Black => Color::White,
        }
    }
    pub fn is_white(self) -> bool {
        matches!(self, Color::White)
    }
    pub fn is_black(self) -> bool {
        matches!(self, Color::Black)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Kind {
    Pawn,
    Knight,
    Bishop,
    Rook,
    Queen,
    King,
}

impl Kind {
    pub fn from_fen_char(c: char) -> Option<Kind> {
        match c {
            'P' | 'p' => Some(Kind::Pawn),
            'N' | 'n' => Some(Kind::Knight),
            'B' | 'b' => Some(Kind::Bishop),
            'R' | 'r' => Some(Kind::Rook),
            'Q' | 'q' => Some(Kind::Queen),
            'K' | 'k' => Some(Kind::King),
            _ => None,
        }
    }
    pub fn fen_char(self, color: Color) -> char {
        let base = match self {
            Kind::Pawn => 'P',
            Kind::Knight => 'N',
            Kind::Bishop => 'B',
            Kind::Rook => 'R',
            Kind::Queen => 'Q',
            Kind::King => 'K',
        };
        if color.is_white() {
            base
        } else {
            base.to_ascii_lowercase()
        }
    }
    /// SAN letter; pawns have none.
    pub fn san_letter(self) -> Option<char> {
        match self {
            Kind::Pawn => None,
            Kind::Knight => Some('N'),
            Kind::Bishop => Some('B'),
            Kind::Rook => Some('R'),
            Kind::Queen => Some('Q'),
            Kind::King => Some('K'),
        }
    }
    pub fn is_promotion_piece(self) -> bool {
        matches!(self, Kind::Knight | Kind::Bishop | Kind::Rook | Kind::Queen)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct Piece {
    pub color: Color,
    pub kind: Kind,
}

pub fn file_of(sq: u8) -> u8 {
    sq % 8
}
pub fn rank_of(sq: u8) -> u8 {
    sq / 8
}
pub fn make_square(file: u8, rank: u8) -> u8 {
    rank * 8 + file
}

pub fn square_name(sq: u8) -> String {
    let mut s = String::with_capacity(2);
    s.push((b'a' + file_of(sq)) as char);
    s.push((b'1' + rank_of(sq)) as char);
    s
}

pub fn parse_square(text: &str) -> Option<u8> {
    let bytes = text.as_bytes();
    if bytes.len() != 2 {
        return None;
    }
    if !bytes[0].is_ascii_lowercase() || !bytes[1].is_ascii_digit() {
        return None;
    }
    let file = bytes[0].wrapping_sub(b'a');
    let rank = bytes[1].wrapping_sub(b'1');
    if file > 7 || rank > 7 {
        return None;
    }
    Some(make_square(file, rank))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Castling {
    pub white_kingside: bool,
    pub white_queenside: bool,
    pub black_kingside: bool,
    pub black_queenside: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Move {
    pub from: u8,
    pub to: u8,
    pub promotion: Option<Kind>,
    pub is_en_passant: bool,
    pub is_castle: bool,
}

impl Move {
    pub fn to_uci(&self) -> String {
        let mut s = square_name(self.from);
        s.push_str(&square_name(self.to));
        if let Some(kind) = self.promotion {
            s.push(kind.fen_char(Color::White).to_ascii_lowercase());
        }
        s
    }
    pub fn from_uci(text: &str) -> Option<Move> {
        let bytes = text.as_bytes();
        if bytes.len() < 4 || bytes.len() > 5 {
            return None;
        }
        let from = parse_square(&text[0..2])?;
        let to = parse_square(&text[2..4])?;
        let promotion = if bytes.len() == 5 {
            Some(Kind::from_fen_char(bytes[4] as char)?)
        } else {
            None
        };
        if promotion.is_some() && !promotion.unwrap().is_promotion_piece() {
            return None;
        }
        Some(Move {
            from,
            to,
            promotion,
            is_en_passant: false,
            is_castle: false,
        })
    }
}

#[derive(Clone, Debug)]
pub struct Board {
    pub squares: [Option<Piece>; 64],
    pub turn: Color,
    pub castling: Castling,
    pub en_passant: Option<u8>,
    pub halfmove: u32,
    pub fullmove: u32,
}

impl Default for Board {
    fn default() -> Self {
        Self::starting_position()
    }
}

impl fmt::Display for Board {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_fen())
    }
}

fn make_move(from: u8, to: u8, promotion: Option<Kind>) -> Move {
    Move {
        from,
        to,
        promotion,
        is_en_passant: false,
        is_castle: false,
    }
}

impl Board {
    pub fn starting_position() -> Board {
        Board::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1")
            .expect("starting position FEN is valid")
    }

    pub fn from_fen(fen: &str) -> Result<Board, String> {
        let parts: Vec<&str> = fen.split_whitespace().collect();
        if parts.len() < 4 {
            return Err("FEN needs at least 4 fields (pieces, side, castling, en-passant)".into());
        }
        let mut squares: [Option<Piece>; 64] = [None; 64];
        let rank_rows: Vec<&str> = parts[0].split('/').collect();
        if rank_rows.len() != 8 {
            return Err(format!("FEN board must have 8 ranks, found {}", rank_rows.len()));
        }
        let mut white_kings = 0u32;
        let mut black_kings = 0u32;
        for (row_idx, row) in rank_rows.iter().enumerate() {
            // First row in the FEN is rank 8.
            let rank = 7 - row_idx as u8;
            let mut file = 0u8;
            for ch in row.chars() {
                if ch.is_ascii_digit() {
                    let n = ch.to_digit(10).ok_or("invalid digit in FEN")? as u8;
                    if n == 0 || n > 8 {
                        return Err("FEN rank digit must be 1-8".into());
                    }
                    file += n;
                } else {
                    let kind = Kind::from_fen_char(ch)
                        .ok_or_else(|| format!("invalid piece '{ch}' in FEN"))?;
                    if file > 7 {
                        return Err("FEN rank overflows 8 files".into());
                    }
                    let color = if ch.is_ascii_uppercase() {
                        Color::White
                    } else {
                        Color::Black
                    };
                    match kind {
                        Kind::King => {
                            if color.is_white() {
                                white_kings += 1;
                            } else {
                                black_kings += 1;
                            }
                        }
                        _ => {}
                    }
                    squares[make_square(file, rank) as usize] = Some(Piece { color, kind });
                    file += 1;
                }
            }
            if file != 8 {
                return Err(format!("FEN rank {} does not cover 8 files", 8 - row_idx));
            }
        }
        if white_kings != 1 || black_kings != 1 {
            return Err("position must contain exactly one white and one black king".into());
        }

        let turn = match parts[1] {
            "w" => Color::White,
            "b" => Color::Black,
            other => return Err(format!("invalid side-to-move '{other}' (expected w or b)")),
        };

        let mut castling = Castling::default();
        if parts[2] != "-" {
            for ch in parts[2].chars() {
                match ch {
                    'K' => castling.white_kingside = true,
                    'Q' => castling.white_queenside = true,
                    'k' => castling.black_kingside = true,
                    'q' => castling.black_queenside = true,
                    _ => return Err(format!("invalid castling right '{ch}'")),
                }
            }
        }

        let en_passant = if parts[3] == "-" {
            None
        } else {
            Some(
                parse_square(parts[3])
                    .ok_or("invalid en-passant square in FEN")?,
            )
        };

        let halfmove = if parts.len() > 4 {
            parts[4]
                .parse::<u32>()
                .map_err(|_| "invalid halfmove clock in FEN".to_string())?
        } else {
            0
        };
        let fullmove = if parts.len() > 5 {
            parts[5]
                .parse::<u32>()
                .map_err(|_| "invalid fullmove number in FEN".to_string())?
        } else {
            1
        };
        if fullmove == 0 {
            return Err("fullmove number must be at least 1".into());
        }

        Ok(Board {
            squares,
            turn,
            castling,
            en_passant,
            halfmove,
            fullmove,
        })
    }

    pub fn to_fen(&self) -> String {
        let mut out = String::new();
        for rank in (0..8).rev() {
            let mut empties = 0u32;
            for file in 0..8 {
                match self.squares[make_square(file, rank) as usize] {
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
        out.push_str(if self.turn.is_white() { " w " } else { " b " });
        let mut rights = String::new();
        if self.castling.white_kingside {
            rights.push('K');
        }
        if self.castling.white_queenside {
            rights.push('Q');
        }
        if self.castling.black_kingside {
            rights.push('k');
        }
        if self.castling.black_queenside {
            rights.push('q');
        }
        out.push_str(if rights.is_empty() { "-" } else { &rights });
        out.push(' ');
        out.push_str(
            &self
                .en_passant
                .map(square_name)
                .unwrap_or_else(|| "-".to_string()),
        );
        out.push(' ');
        out.push_str(&self.halfmove.to_string());
        out.push(' ');
        out.push_str(&self.fullmove.to_string());
        out
    }

    pub fn piece_at(&self, sq: u8) -> Option<Piece> {
        self.squares[sq as usize]
    }

    fn king_square(&self, color: Color) -> Option<u8> {
        self.squares
            .iter()
            .enumerate()
            .find(|(_, p)| matches!(p, Some(Piece { color: c, kind: Kind::King }) if *c == color))
            .map(|(i, _)| i as u8)
    }

    pub fn is_attacked(&self, target: u8, by: Color) -> bool {
        let tf = file_of(target) as i32;
        let tr = rank_of(target) as i32;

        // Pawns: a white pawn attacking `target` sits one rank below it.
        let pawn_rank = if by.is_white() { tr - 1 } else { tr + 1 };
        if (0..8).contains(&pawn_rank) {
            for df in [-1i32, 1] {
                let f = tf + df;
                if (0..8).contains(&f) {
                    if let Some(Piece { color, kind: Kind::Pawn }) =
                        self.piece_at(make_square(f as u8, pawn_rank as u8))
                    {
                        if color == by {
                            return true;
                        }
                    }
                }
            }
        }

        // Knights.
        for (df, dr) in [
            (1, 2),
            (2, 1),
            (2, -1),
            (1, -2),
            (-1, -2),
            (-2, -1),
            (-2, 1),
            (-1, 2),
        ] {
            let f = tf + df;
            let r = tr + dr;
            if (0..8).contains(&f) && (0..8).contains(&r) {
                if let Some(Piece { color, kind: Kind::Knight }) =
                    self.piece_at(make_square(f as u8, r as u8))
                {
                    if color == by {
                        return true;
                    }
                }
            }
        }

        // King.
        for df in -1..=1i32 {
            for dr in -1..=1i32 {
                if df == 0 && dr == 0 {
                    continue;
                }
                let f = tf + df;
                let r = tr + dr;
                if (0..8).contains(&f) && (0..8).contains(&r) {
                    if let Some(Piece { color, kind: Kind::King }) =
                        self.piece_at(make_square(f as u8, r as u8))
                    {
                        if color == by {
                            return true;
                        }
                    }
                }
            }
        }

        // Sliding pieces.
        let directions: &[((i32, i32), &[Kind])] = &[
            ((1, 0), &[Kind::Rook, Kind::Queen]),
            ((-1, 0), &[Kind::Rook, Kind::Queen]),
            ((0, 1), &[Kind::Rook, Kind::Queen]),
            ((0, -1), &[Kind::Rook, Kind::Queen]),
            ((1, 1), &[Kind::Bishop, Kind::Queen]),
            ((1, -1), &[Kind::Bishop, Kind::Queen]),
            ((-1, 1), &[Kind::Bishop, Kind::Queen]),
            ((-1, -1), &[Kind::Bishop, Kind::Queen]),
        ];
        for ((df, dr), kinds) in directions {
            let mut f = tf + df;
            let mut r = tr + dr;
            while (0..8).contains(&f) && (0..8).contains(&r) {
                if let Some(piece) = self.piece_at(make_square(f as u8, r as u8)) {
                    if piece.color == by && kinds.contains(&piece.kind) {
                        return true;
                    }
                    break; // any piece blocks the ray
                }
                f += df;
                r += dr;
            }
        }
        false
    }

    pub fn is_in_check(&self, color: Color) -> bool {
        match self.king_square(color) {
            Some(king) => self.is_attacked(king, color.opposite()),
            None => false,
        }
    }

    fn pseudo_legal_moves(&self) -> Vec<Move> {
        let mut moves = Vec::new();
        for sq in 0..64u8 {
            let piece = match self.piece_at(sq) {
                Some(p) if p.color == self.turn => p,
                _ => continue,
            };
            let (f, r) = (file_of(sq) as i32, rank_of(sq) as i32);
            match piece.kind {
                Kind::Pawn => {
                    let dir: i32 = if piece.color.is_white() { 1 } else { -1 };
                    let start_rank: i32 = if piece.color.is_white() { 1 } else { 6 };
                    let promo_rank: i32 = if piece.color.is_white() { 7 } else { 0 };
                    let one_r = r + dir;
                    if (0..8).contains(&one_r) && self.piece_at(make_square(f as u8, one_r as u8)).is_none()
                    {
                        if one_r == promo_rank {
                            for kind in [Kind::Queen, Kind::Rook, Kind::Bishop, Kind::Knight] {
                                moves.push(make_move(sq, make_square(f as u8, one_r as u8), Some(kind)));
                            }
                        } else {
                            moves.push(make_move(sq, make_square(f as u8, one_r as u8), None));
                            let two_r = r + 2 * dir;
                            if r == start_rank
                                && self
                                    .piece_at(make_square(f as u8, two_r as u8))
                                    .is_none()
                            {
                                moves.push(make_move(sq, make_square(f as u8, two_r as u8), None));
                            }
                        }
                    }
                    for df in [-1i32, 1] {
                        let nf = f + df;
                        let nr = r + dir;
                        if !(0..8).contains(&nf) || !(0..8).contains(&nr) {
                            continue;
                        }
                        let target = make_square(nf as u8, nr as u8);
                        let is_ep = self.en_passant == Some(target);
                        let capturable = matches!(
                            self.piece_at(target),
                            Some(p) if p.color != piece.color
                        );
                        if capturable || is_ep {
                            if nr == promo_rank {
                                for kind in [Kind::Queen, Kind::Rook, Kind::Bishop, Kind::Knight] {
                                    let mut mv = Move {
                                        from: sq,
                                        to: target,
                                        promotion: Some(kind),
                                        is_en_passant: false,
                                        is_castle: false,
                                    };
                                    if is_ep {
                                        mv.is_en_passant = true;
                                    }
                                    moves.push(mv);
                                }
                            } else {
                                moves.push(Move {
                                    from: sq,
                                    to: target,
                                    promotion: None,
                                    is_en_passant: is_ep,
                                    is_castle: false,
                                });
                            }
                        }
                    }
                }
                Kind::Knight => {
                    for (df, dr) in [
                        (1, 2),
                        (2, 1),
                        (2, -1),
                        (1, -2),
                        (-1, -2),
                        (-2, -1),
                        (-2, 1),
                        (-1, 2),
                    ] {
                        let nf = f + df;
                        let nr = r + dr;
                        if (0..8).contains(&nf) && (0..8).contains(&nr) {
                            let target = make_square(nf as u8, nr as u8);
                            if !matches!(self.piece_at(target), Some(p) if p.color == piece.color) {
                                moves.push(make_move(sq, target, None));
                            }
                        }
                    }
                }
                Kind::King => {
                    for df in -1..=1i32 {
                        for dr in -1..=1i32 {
                            if df == 0 && dr == 0 {
                                continue;
                            }
                            let nf = f + df;
                            let nr = r + dr;
                            if (0..8).contains(&nf) && (0..8).contains(&nr) {
                                let target = make_square(nf as u8, nr as u8);
                                if !matches!(self.piece_at(target), Some(p) if p.color == piece.color)
                                {
                                    moves.push(make_move(sq, target, None));
                                }
                            }
                        }
                    }
                    // Castling: rights + empty squares. Attack checks happen in
                    // legal_moves().
                    let home_rank: u8 = if piece.color.is_white() { 0 } else { 7 };
                    if r == home_rank as i32 && f == 4 {
                        let (ks_right, qs_right) = if piece.color.is_white() {
                            (self.castling.white_kingside, self.castling.white_queenside)
                        } else {
                            (self.castling.black_kingside, self.castling.black_queenside)
                        };
                        if ks_right
                            && self.piece_at(make_square(5, home_rank)).is_none()
                            && self.piece_at(make_square(6, home_rank)).is_none()
                            && matches!(
                                self.piece_at(make_square(7, home_rank)),
                                Some(Piece { kind: Kind::Rook, color }) if color == piece.color
                            )
                        {
                            moves.push(Move {
                                from: sq,
                                to: make_square(6, home_rank),
                                promotion: None,
                                is_en_passant: false,
                                is_castle: true,
                            });
                        }
                        if qs_right
                            && self.piece_at(make_square(3, home_rank)).is_none()
                            && self.piece_at(make_square(2, home_rank)).is_none()
                            && self.piece_at(make_square(1, home_rank)).is_none()
                            && matches!(
                                self.piece_at(make_square(0, home_rank)),
                                Some(Piece { kind: Kind::Rook, color }) if color == piece.color
                            )
                        {
                            moves.push(Move {
                                from: sq,
                                to: make_square(2, home_rank),
                                promotion: None,
                                is_en_passant: false,
                                is_castle: true,
                            });
                        }
                    }
                }
                Kind::Bishop | Kind::Rook | Kind::Queen => {
                    let dirs: &[(i32, i32)] = match piece.kind {
                        Kind::Bishop => &[(1, 1), (1, -1), (-1, 1), (-1, -1)],
                        Kind::Rook => &[(1, 0), (-1, 0), (0, 1), (0, -1)],
                        _ => &[
                            (1, 1),
                            (1, -1),
                            (-1, 1),
                            (-1, -1),
                            (1, 0),
                            (-1, 0),
                            (0, 1),
                            (0, -1),
                        ],
                    };
                    for &(df, dr) in dirs {
                        let mut nf = f + df;
                        let mut nr = r + dr;
                        while (0..8).contains(&nf) && (0..8).contains(&nr) {
                            let target = make_square(nf as u8, nr as u8);
                            match self.piece_at(target) {
                                None => moves.push(make_move(sq, target, None)),
                                Some(p) if p.color != piece.color => {
                                    moves.push(make_move(sq, target, None));
                                    break;
                                }
                                _ => break,
                            }
                            nf += df;
                            nr += dr;
                        }
                    }
                }
            }
        }
        moves
    }

    pub fn legal_moves(&self) -> Vec<Move> {
        let mut legal = Vec::new();
        for mv in self.pseudo_legal_moves() {
            if mv.is_castle {
                // King may not castle out of, through, or into check.
                let rank = rank_of(mv.from);
                let direction: i32 = if mv.to > mv.from { 1 } else { -1 };
                let mut ok = !self.is_in_check(self.turn);
                if ok {
                    let transit = make_square((file_of(mv.from) as i32 + direction) as u8, rank);
                    ok = !self.is_attacked(transit, self.turn.opposite());
                }
                if ok {
                    ok = !self.is_attacked(mv.to, self.turn.opposite());
                }
                if ok {
                    legal.push(mv);
                }
                continue;
            }
            let mut next = self.clone();
            next.apply(mv);
            if !next.is_in_check(self.turn) {
                legal.push(mv);
            }
        }
        legal
    }

    /// Apply a (legal) move to this board, updating all state.
    pub fn apply(&mut self, mv: Move) {
        let piece = self.piece_at(mv.from).expect("apply: no piece on from-square");
        let is_capture = self.piece_at(mv.to).is_some() || mv.is_en_passant;

        // Castling rights: king or rook moves, or a rook is captured on its home square.
        if piece.kind == Kind::King {
            if piece.color.is_white() {
                self.castling.white_kingside = false;
                self.castling.white_queenside = false;
            } else {
                self.castling.black_kingside = false;
                self.castling.black_queenside = false;
            }
        }
        let clear_rook_right = |this: &mut Board, sq: u8| match sq {
            7 if this.castling.white_kingside => this.castling.white_kingside = false,
            0 if this.castling.white_queenside => this.castling.white_queenside = false,
            63 if this.castling.black_kingside => this.castling.black_kingside = false,
            56 if this.castling.black_queenside => this.castling.black_queenside = false,
            _ => {}
        };
        clear_rook_right(self, mv.from);
        clear_rook_right(self, mv.to);

        // Move the piece.
        self.squares[mv.from as usize] = None;
        if mv.is_en_passant {
            let captured_rank = rank_of(mv.from);
            self.squares[make_square(file_of(mv.to), captured_rank) as usize] = None;
        }
        let moved = if let Some(kind) = mv.promotion {
            Piece {
                color: piece.color,
                kind,
            }
        } else {
            piece
        };
        self.squares[mv.to as usize] = Some(moved);

        // Castle: swing the rook too.
        if mv.is_castle {
            let rank = rank_of(mv.from);
            let (rook_from, rook_to) = if mv.to > mv.from {
                (make_square(7, rank), make_square(5, rank))
            } else {
                (make_square(0, rank), make_square(3, rank))
            };
            self.squares[rook_to as usize] = self.squares[rook_from as usize];
            self.squares[rook_from as usize] = None;
        }

        // En passant target: only after a two-square pawn push.
        self.en_passant = if piece.kind == Kind::Pawn && (mv.to as i32 - mv.from as i32).abs() == 16 {
            Some(make_square(file_of(mv.from), (rank_of(mv.from) + rank_of(mv.to)) / 2))
        } else {
            None
        };

        self.halfmove = if piece.kind == Kind::Pawn || is_capture {
            0
        } else {
            self.halfmove + 1
        };
        if self.turn.is_black() {
            self.fullmove += 1;
        }
        self.turn = self.turn.opposite();
    }

    /// Find the legal move matching a UCI string (`e2e4`, `e7e8q`, ...).
    pub fn find_move(&self, uci: &str) -> Option<Move> {
        let wanted = Move::from_uci(uci)?;
        self.legal_moves()
            .into_iter()
            .find(|m| m.from == wanted.from && m.to == wanted.to && m.promotion == wanted.promotion)
    }

    /// If `after` differs from `self` by exactly one legal move, return it.
    /// Used by the real-time scanner to infer whose turn it is from two
    /// consecutive detections. Castling rights, en-passant and counters are
    /// ignored — only piece placement must match.
    pub fn find_move_to(&self, after: &Board) -> Option<Move> {
        for mv in self.legal_moves() {
            let mut next = self.clone();
            next.apply(mv);
            if next.squares == after.squares {
                return Some(mv);
            }
        }
        None
    }

    /// SAN for a legal move in the current position.
    pub fn move_to_san(&self, mv: Move) -> String {
        let piece = self.piece_at(mv.from).expect("SAN: no piece on from-square");
        let is_capture = self.piece_at(mv.to).is_some() || mv.is_en_passant;
        let mut san = String::new();

        if mv.is_castle {
            san.push_str(if mv.to > mv.from { "O-O" } else { "O-O-O" });
        } else if piece.kind == Kind::Pawn {
            if is_capture {
                san.push((b'a' + file_of(mv.from)) as char);
                san.push('x');
            }
            san.push_str(&square_name(mv.to));
            if let Some(kind) = mv.promotion {
                san.push('=');
                san.push(kind.fen_char(Color::White));
            }
        } else {
            san.push(piece.kind.san_letter().unwrap());
            // Disambiguation against other same-kind pieces that can also
            // legally move to the same square.
            let mut others = self
                .legal_moves()
                .into_iter()
                .filter(|other| {
                    other.to == mv.to
                        && other.from != mv.from
                        && self.piece_at(other.from) == Some(piece)
                })
                .collect::<Vec<_>>();
            others.sort_by_key(|m| m.from);
            if !others.is_empty() {
                let same_file = others.iter().any(|o| file_of(o.from) == file_of(mv.from));
                let same_rank = others.iter().any(|o| rank_of(o.from) == rank_of(mv.from));
                if !same_file {
                    san.push((b'a' + file_of(mv.from)) as char);
                } else if !same_rank {
                    san.push((b'1' + rank_of(mv.from)) as char);
                } else {
                    san.push((b'a' + file_of(mv.from)) as char);
                    san.push((b'1' + rank_of(mv.from)) as char);
                }
            }
            if is_capture {
                san.push('x');
            }
            san.push_str(&square_name(mv.to));
        }

        // Check / checkmate suffix.
        let mut next = self.clone();
        next.apply(mv);
        if next.is_in_check(next.turn) {
            san.push(if next.legal_moves().is_empty() { '#' } else { '+' });
        }
        san
    }

    /// Parse a UCI move, convert it to SAN, and return `(move, san)`.
    pub fn uci_to_san(&self, uci: &str) -> Option<(Move, String)> {
        let mv = self.find_move(uci)?;
        let san = self.move_to_san(mv);
        Some((mv, san))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_position_has_20_legal_moves() {
        let board = Board::starting_position();
        assert_eq!(board.legal_moves().len(), 20);
        assert_eq!(
            board.to_fen(),
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
        );
    }

    #[test]
    fn fen_roundtrip() {
        let fen = "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1";
        let board = Board::from_fen(fen).unwrap();
        assert_eq!(board.to_fen(), fen);
    }

    #[test]
    fn fen_rejects_bad_input() {
        assert!(Board::from_fen("8/8/8/8/8/8/8/8 w - - 0 1").is_err()); // no kings
        assert!(Board::from_fen("not a fen").is_err());
        assert!(Board::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR x KQkq - 0 1").is_err());
    }

    #[test]
    fn basic_san_and_reply_count() {
        let mut board = Board::starting_position();
        let (_, san) = board.uci_to_san("e2e4").unwrap();
        assert_eq!(san, "e4");
        board.apply(board.find_move("e2e4").unwrap());
        assert_eq!(board.legal_moves().len(), 20);
        let (_, san) = board.uci_to_san("g8f6").unwrap();
        assert_eq!(san, "Nf6");
    }

    #[test]
    fn fools_mate() {
        let mut board = Board::starting_position();
        for uci in ["f2f3", "e7e5", "g2g4"] {
            board.apply(board.find_move(uci).unwrap());
        }
        let (_, san) = board.uci_to_san("d8h4").unwrap();
        assert_eq!(san, "Qh4#");
        board.apply(board.find_move("d8h4").unwrap());
        assert!(board.legal_moves().is_empty());
        assert!(board.is_in_check(Color::White));
    }

    #[test]
    fn castling_is_legal_when_path_is_clear() {
        let board = Board::from_fen("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1").unwrap();
        let ucis: Vec<String> = board.legal_moves().iter().map(Move::to_uci).collect();
        assert!(ucis.contains(&"e1g1".to_string()));
        assert!(ucis.contains(&"e1c1".to_string()));
        assert_eq!(board.move_to_san(board.find_move("e1g1").unwrap()), "O-O");
        assert_eq!(board.move_to_san(board.find_move("e1c1").unwrap()), "O-O-O");
    }

    #[test]
    fn en_passant_capture_exists() {
        let board = Board::from_fen("8/8/8/2Pp4/8/8/8/K6k w - d6 0 1").unwrap();
        let mv = board.find_move("c5d6").unwrap();
        assert!(mv.is_en_passant);
        assert_eq!(board.move_to_san(mv), "cxd6");
    }

    #[test]
    fn knight_disambiguation() {
        let board = Board::from_fen("7k/8/8/8/8/8/8/1N3N1K w - - 0 1").unwrap();
        assert_eq!(board.move_to_san(board.find_move("b1d2").unwrap()), "Nbd2");
        assert_eq!(board.move_to_san(board.find_move("f1d2").unwrap()), "Nfd2");
    }

    #[test]
    fn promotion_san() {
        let board = Board::from_fen("8/P7/8/8/8/8/1k5K/8 w - - 0 1").unwrap();
        let mv = board.find_move("a7a8q").unwrap_or_else(|| {
            panic!(
                "a7a8q not legal; legal moves: {:?}",
                board.legal_moves().iter().map(Move::to_uci).collect::<Vec<_>>()
            )
        });
        assert_eq!(board.move_to_san(mv), "a8=Q");
        assert_eq!(board.move_to_san(board.find_move("a7a8n").unwrap()), "a8=N");
    }

    #[test]
    fn check_suffix() {
        // Queen to h7 checks the king on g8, but f8 is still an escape.
        let board = Board::from_fen("6k1/8/8/8/8/8/8/K6Q w - - 0 1").unwrap();
        assert_eq!(board.move_to_san(board.find_move("h1h7").unwrap()), "Qh7+");
    }

    #[test]
    fn checkmate_suffix() {
        // Back-rank mate: Ra8 checks the king on g8; f8/h8 are covered by
        // the rook and the king's own pawns block f7/g7/h7.
        let board = Board::from_fen("6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1").unwrap();
        assert_eq!(board.move_to_san(board.find_move("a1a8").unwrap()), "Ra8#");
    }

    #[test]
    fn illegal_move_is_rejected() {
        let board = Board::starting_position();
        assert!(board.find_move("e2e5").is_none());
        assert!(board.find_move("e7e5").is_none()); // wrong side
        assert!(board.find_move("zzzz").is_none());
    }

    #[test]
    fn find_move_to_matches_a_single_legal_move() {
        let start = Board::starting_position();
        // 1. e4 (black to move in the resulting FEN, counters differ too)
        let after = Board::from_fen("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1")
            .unwrap();
        let mv = start.find_move_to(&after).unwrap();
        assert_eq!(mv.to_uci(), "e2e4");
        // Two moves away is not a single legal move.
        let after2 = Board::from_fen("rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq e6 0 2")
            .unwrap();
        assert!(start.find_move_to(&after2).is_none());
        // Identical positions are not a move either.
        assert!(start.find_move_to(&start).is_none());
    }
}
