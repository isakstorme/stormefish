//! A chess position: the pieces, whose turn it is, castling rights, en passant
//! and the move counters. Reads and writes FEN, and plays moves.
//!
//! Standard chess only: castling assumes the king and rooks start on their usual
//! squares.

use std::fmt;
use std::str::FromStr;

use crate::attacks;
use crate::bitboard::BitBoard;
use crate::types::{Color, Move, Piece, Square};

/// Castling rights are four bits: `1 << (2 * color + wing)`.
pub(crate) const KINGSIDE: usize = 0;
pub(crate) const QUEENSIDE: usize = 1;
const CASTLING_LETTERS: [char; 4] = ['K', 'Q', 'k', 'q'];

const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Position {
    pieces: [BitBoard; 6],
    colors: [BitBoard; 2],
    /// The same pieces by square, to look one up quickly.
    squares: [Option<Piece>; 64],
    side: Color,
    castling: u8,
    en_passant: Option<Square>,
    halfmove_clock: u16,
    fullmove_number: u16,
    /// Enemy pieces giving check to the side to move.
    checkers: BitBoard,
    /// Pieces of the side to move that shield their king from a slider.
    pinned: BitBoard,
    hash: u64,
    pawn_hash: u64,
    piece_hashes: [u64; 2],
}

impl Default for Position {
    fn default() -> Position {
        START_FEN.parse().unwrap()
    }
}

impl Position {
    /// No pieces at all, which is only a start for building a position.
    pub(crate) const EMPTY: Position = Position {
        pieces: [BitBoard::EMPTY; 6],
        colors: [BitBoard::EMPTY; 2],
        squares: [None; 64],
        side: Color::White,
        castling: 0,
        en_passant: None,
        halfmove_clock: 0,
        fullmove_number: 1,
        checkers: BitBoard::EMPTY,
        pinned: BitBoard::EMPTY,
        hash: 0,
        pawn_hash: 0,
        piece_hashes: [0; 2],
    };

    pub fn side_to_move(&self) -> Color {
        self.side
    }

    pub fn pieces(&self, piece: Piece) -> BitBoard {
        self.pieces[piece as usize]
    }

    pub fn colors(&self, color: Color) -> BitBoard {
        self.colors[color as usize]
    }

    pub fn colored_pieces(&self, color: Color, piece: Piece) -> BitBoard {
        self.colors(color) & self.pieces(piece)
    }

    pub fn occupied(&self) -> BitBoard {
        self.colors[0] | self.colors[1]
    }

    pub fn piece_on(&self, sq: Square) -> Option<Piece> {
        self.squares[sq.index()]
    }

    pub fn color_on(&self, sq: Square) -> Option<Color> {
        [Color::White, Color::Black].into_iter().find(|&c| self.colors(c).has(sq))
    }

    /// The squares where another position has something else.
    pub(crate) fn changed_squares(&self, other: &Position) -> BitBoard {
        let changed = |a: &[BitBoard], b: &[BitBoard]| {
            a.iter().zip(b).fold(BitBoard::EMPTY, |all, (&a, &b)| all | (a ^ b))
        };
        changed(&self.pieces, &other.pieces) | changed(&self.colors, &other.colors)
    }

    pub fn king(&self, color: Color) -> Square {
        self.colored_pieces(color, Piece::King).first().expect("a position has two kings")
    }

    /// The square behind a pawn that just moved two squares, only if a legal en
    /// passant capture exists. So two positions with the same moves available
    /// are equal, and have the same hash, as the repetition rule needs.
    pub fn en_passant(&self) -> Option<Square> {
        self.en_passant
    }

    /// Moves by either side since the last capture or pawn move.
    pub fn halfmove_clock(&self) -> u16 {
        self.halfmove_clock
    }

    pub fn checkers(&self) -> BitBoard {
        self.checkers
    }

    pub(crate) fn pinned(&self) -> BitBoard {
        self.pinned
    }

    /// Identifies the position: pieces, side to move, castling rights and en
    /// passant, but not the move counters.
    pub fn hash(&self) -> u64 {
        self.hash
    }

    /// Identifies the squares of the pawns of both colours, and nothing else.
    pub fn pawn_hash(&self) -> u64 {
        self.pawn_hash
    }

    /// Identifies the squares of the other pieces of one colour, the king included.
    pub fn piece_hash(&self, color: Color) -> u64 {
        self.piece_hashes[color as usize]
    }

    pub(crate) fn can_castle(&self, color: Color, wing: usize) -> bool {
        self.castling & castling_bit(color, wing) != 0
    }

    /// Pieces of both colours that attack a square, given these occupied squares.
    pub fn attackers(&self, sq: Square, occupied: BitBoard) -> BitBoard {
        let queens = self.pieces(Piece::Queen);
        (attacks::pawn(Color::White, sq) & self.colored_pieces(Color::Black, Piece::Pawn))
            | (attacks::pawn(Color::Black, sq) & self.colored_pieces(Color::White, Piece::Pawn))
            | (attacks::knight(sq) & self.pieces(Piece::Knight))
            | (attacks::king(sq) & self.pieces(Piece::King))
            | (attacks::bishop(sq, occupied) & (self.pieces(Piece::Bishop) | queens))
            | (attacks::rook(sq, occupied) & (self.pieces(Piece::Rook) | queens))
    }

    /// Every square attacked by a colour, given these occupied squares.
    pub fn attacked_by(&self, color: Color, occupied: BitBoard) -> BitBoard {
        let queens = self.pieces(Piece::Queen);
        let mut attacked = attacks::pawns(color, self.colored_pieces(color, Piece::Pawn))
            | attacks::king(self.king(color));
        for sq in self.colored_pieces(color, Piece::Knight) {
            attacked |= attacks::knight(sq);
        }
        for sq in self.colors(color) & (self.pieces(Piece::Bishop) | queens) {
            attacked |= attacks::bishop(sq, occupied);
        }
        for sq in self.colors(color) & (self.pieces(Piece::Rook) | queens) {
            attacked |= attacks::rook(sq, occupied);
        }
        attacked
    }

    /// Whether the en passant capture from `from` to `to` keeps the king safe. It
    /// is the only move that removes a piece from a third square, so pins do not
    /// cover it.
    pub(crate) fn en_passant_is_safe(&self, from: Square, to: Square) -> bool {
        let captured = BitBoard::from_square(Square::new(to.file(), from.rank()));
        let occupied =
            (self.occupied() ^ BitBoard::from_square(from) ^ captured) | BitBoard::from_square(to);
        let enemies = self.colors(!self.side) & !captured;
        (self.attackers(self.king(self.side), occupied) & enemies).is_empty()
    }

    pub fn is_en_passant(&self, mv: Move) -> bool {
        self.en_passant == Some(mv.to) && self.piece_on(mv.from) == Some(Piece::Pawn)
    }

    pub fn is_capture(&self, mv: Move) -> bool {
        self.colors(!self.side).has(mv.to) || self.is_en_passant(mv)
    }

    /// The position after passing the turn, or `None` when in check.
    pub fn null_move(&self) -> Option<Position> {
        if !self.checkers.is_empty() {
            return None;
        }
        let mut next = self.clone();
        next.set_en_passant(None);
        next.halfmove_clock = next.halfmove_clock.saturating_add(1);
        next.end_turn();
        Some(next)
    }

    /// Plays a move, which must be legal in this position.
    pub fn play(&mut self, mv: Move) {
        let us = self.side;
        let piece = self.piece_on(mv.from).expect("no piece to move");
        self.set_en_passant(None);
        self.halfmove_clock = self.halfmove_clock.saturating_add(1);
        if piece == Piece::Pawn {
            self.halfmove_clock = 0;
        }
        if self.colors(!us).has(mv.to) {
            let captured = self.piece_on(mv.to).expect("the squares match the bitboards");
            self.remove(!us, captured, mv.to);
            self.halfmove_clock = 0;
        } else if piece == Piece::Pawn && mv.from.file() != mv.to.file() {
            // A pawn capturing on an empty square is en passant.
            self.remove(!us, Piece::Pawn, Square::new(mv.to.file(), mv.from.rank()));
        }
        self.remove(us, piece, mv.from);
        self.add(us, mv.promotion.unwrap_or(piece), mv.to);
        if piece == Piece::King && mv.from.file().abs_diff(mv.to.file()) == 2 {
            let (rook_from, rook_to) = if mv.to.file() == 6 { (7, 5) } else { (0, 3) };
            self.remove(us, Piece::Rook, Square::new(rook_from, mv.from.rank()));
            self.add(us, Piece::Rook, Square::new(rook_to, mv.from.rank()));
        }
        let kept = CASTLING_KEPT[mv.from.index()] & CASTLING_KEPT[mv.to.index()];
        if self.castling & !kept != 0 {
            self.set_castling(self.castling & kept);
        }
        self.end_turn();
        if piece == Piece::Pawn && mv.from.rank().abs_diff(mv.to.rank()) == 2 {
            let passed = Square::new(mv.to.file(), (mv.from.rank() + mv.to.rank()) / 2);
            self.offer_en_passant(passed);
        }
    }

    fn end_turn(&mut self) {
        self.fullmove_number = self.fullmove_number.saturating_add(self.side as u16);
        self.side = !self.side;
        self.hash ^= KEYS.side;
        self.find_checkers_and_pins();
    }

    fn add(&mut self, color: Color, piece: Piece, sq: Square) {
        self.toggle(color, piece, sq);
        self.squares[sq.index()] = Some(piece);
    }

    fn remove(&mut self, color: Color, piece: Piece, sq: Square) {
        self.toggle(color, piece, sq);
        self.squares[sq.index()] = None;
    }

    /// Flips a piece on a square in the bitboards and the hashes.
    fn toggle(&mut self, color: Color, piece: Piece, sq: Square) {
        let bit = BitBoard::from_square(sq);
        self.colors[color as usize] ^= bit;
        self.pieces[piece as usize] ^= bit;
        let key = KEYS.pieces[color as usize][piece as usize][sq.index()];
        self.hash ^= key;
        if piece == Piece::Pawn {
            self.pawn_hash ^= key;
        } else {
            self.piece_hashes[color as usize] ^= key;
        }
    }

    fn set_castling(&mut self, rights: u8) {
        self.hash ^= KEYS.castling[self.castling as usize] ^ KEYS.castling[rights as usize];
        self.castling = rights;
    }

    fn set_en_passant(&mut self, square: Option<Square>) {
        for sq in [self.en_passant, square].into_iter().flatten() {
            self.hash ^= KEYS.en_passant[sq.file()];
        }
        self.en_passant = square;
    }

    /// Records `passed` as the en passant square if a pawn of the side to move can
    /// legally capture there.
    fn offer_en_passant(&mut self, passed: Square) {
        let mut pawns =
            attacks::pawn(!self.side, passed) & self.colored_pieces(self.side, Piece::Pawn);
        if pawns.any(|from| self.en_passant_is_safe(from, passed)) {
            self.set_en_passant(Some(passed));
        }
    }

    fn find_checkers_and_pins(&mut self) {
        let king = self.king(self.side);
        let enemies = self.colors(!self.side);
        let queens = self.pieces(Piece::Queen);
        self.checkers = enemies
            & ((attacks::pawn(self.side, king) & self.pieces(Piece::Pawn))
                | (attacks::knight(king) & self.pieces(Piece::Knight)));
        self.pinned = BitBoard::EMPTY;
        // Sliders that would attack the king on an empty board.
        let sliders = (attacks::diagonals(king) & (self.pieces(Piece::Bishop) | queens))
            | (attacks::straights(king) & (self.pieces(Piece::Rook) | queens));
        for slider in sliders & enemies {
            let shield = attacks::between(king, slider) & self.occupied();
            match shield.len() {
                0 => self.checkers |= BitBoard::from_square(slider),
                1 => self.pinned |= shield & !enemies,
                _ => {}
            }
        }
    }
}

const fn castling_bit(color: Color, wing: usize) -> u8 {
    1 << (2 * color as usize + wing)
}

/// The castling rights that survive a move from or to each square: a king move
/// loses both, and a rook leaving or being captured at home loses one.
static CASTLING_KEPT: [u8; 64] = {
    let mut kept = [0b1111; 64];
    let mut i = 0;
    while i < 2 {
        let (color, rank) = if i == 0 { (Color::White, 0) } else { (Color::Black, 7) };
        let (king, queen) = (castling_bit(color, KINGSIDE), castling_bit(color, QUEENSIDE));
        kept[Square::new(7, rank).index()] &= !king;
        kept[Square::new(0, rank).index()] &= !queen;
        kept[Square::new(4, rank).index()] &= !(king | queen);
        i += 1;
    }
    kept
};

/// Zobrist hashing: a random number for every feature, combined with xor, so a
/// move only has to update what it changes.
struct Keys {
    pieces: [[[u64; 64]; 6]; 2],
    castling: [u64; 16],
    en_passant: [u64; 8],
    side: u64,
}

static KEYS: Keys = {
    let mut keys = Keys { pieces: [[[0; 64]; 6]; 2], castling: [0; 16], en_passant: [0; 8], side: 0 };
    let mut i = 0;
    while i < 2 * 6 * 64 {
        keys.pieces[i / 384][i / 64 % 6][i % 64] = random(i as u64);
        i += 1;
    }
    let mut j = 0;
    while j < 16 {
        keys.castling[j] = random((i + j) as u64);
        if j < 8 {
            keys.en_passant[j] = random((i + 16 + j) as u64);
        }
        j += 1;
    }
    keys.side = random((i + 24) as u64);
    keys
};

/// The `n`th number of the SplitMix64 generator (public domain).
const fn random(n: u64) -> u64 {
    let z = (n + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Reads FEN. The two move counters may be left out.
impl FromStr for Position {
    type Err = String;

    fn from_str(fen: &str) -> Result<Position, String> {
        let fields: Vec<&str> = fen.split_whitespace().collect();
        let (&[board, side, castling, en_passant], counters) =
            fields.split_first_chunk().ok_or("a FEN needs at least four fields")?;
        let mut position = Position { hash: KEYS.castling[0], ..Position::EMPTY };
        position.read_board(board)?;
        match side {
            "w" => {}
            "b" => {
                position.side = Color::Black;
                position.hash ^= KEYS.side;
            }
            _ => return Err(format!("invalid side to move {side:?}")),
        }
        for color in [Color::White, Color::Black] {
            if position.colored_pieces(color, Piece::King).len() != 1 {
                return Err("each side needs exactly one king".into());
            }
        }
        if !(position.pieces(Piece::Pawn) & (BitBoard::rank(0) | BitBoard::rank(7))).is_empty() {
            return Err("pawns cannot stand on the first or last rank".into());
        }
        let (us, them) = (position.side, !position.side);
        let in_reach = position.attackers(position.king(them), position.occupied());
        if !(in_reach & position.colors(us)).is_empty() {
            return Err("the side to move could capture the king".into());
        }
        position.read_castling(castling)?;
        position.find_checkers_and_pins();
        position.read_en_passant(en_passant)?;
        let counter = |index: usize, default: u16| match counters.get(index) {
            Some(text) => text.parse().map_err(|_| format!("invalid move counter {text:?}")),
            None => Ok(default),
        };
        position.halfmove_clock = counter(0, 0)?;
        position.fullmove_number = counter(1, 1)?;
        if counters.len() > 2 {
            return Err("too many fields".into());
        }
        Ok(position)
    }
}

impl Position {
    fn read_board(&mut self, text: &str) -> Result<(), String> {
        let rows: Vec<&str> = text.split('/').collect();
        if rows.len() != 8 {
            return Err("the board needs eight ranks".into());
        }
        for (row, rank) in rows.into_iter().zip((0..8).rev()) {
            let mut file = 0;
            for c in row.chars() {
                if let Some(empty @ 1..=8) = c.to_digit(10) {
                    file += empty as usize;
                } else {
                    let piece = Piece::from_letter(c.to_ascii_lowercase())
                        .ok_or_else(|| format!("invalid piece {c:?}"))?;
                    let color = if c.is_ascii_uppercase() { Color::White } else { Color::Black };
                    if file < 8 {
                        self.add(color, piece, Square::new(file, rank));
                    }
                    file += 1;
                }
            }
            if file != 8 {
                return Err(format!("rank {row:?} does not have eight squares"));
            }
        }
        Ok(())
    }

    fn read_castling(&mut self, text: &str) -> Result<(), String> {
        let mut rights = 0;
        for c in text.chars().filter(|_| text != "-") {
            let i = CASTLING_LETTERS.iter().position(|&l| l == c);
            let i = i.ok_or_else(|| format!("invalid castling rights {text:?}"))?;
            let (color, rank) = if i < 2 { (Color::White, 0) } else { (Color::Black, 7) };
            let rook = Square::new(if i % 2 == KINGSIDE { 7 } else { 0 }, rank);
            if self.king(color) != Square::new(4, rank)
                || !self.colored_pieces(color, Piece::Rook).has(rook)
            {
                return Err(format!("castling right {c} without king and rook at home"));
            }
            rights |= 1 << i;
        }
        self.set_castling(rights);
        Ok(())
    }

    fn read_en_passant(&mut self, text: &str) -> Result<(), String> {
        if text == "-" {
            return Ok(());
        }
        let sq: Square = text.parse()?;
        // Ranks of the en passant square, the pawn that passed it, and its start.
        let (rank, pawn, start) = if self.side == Color::White { (5, 4, 6) } else { (2, 3, 1) };
        let on_file = |rank| Square::new(sq.file(), rank);
        if sq.rank() != rank
            || !self.colored_pieces(!self.side, Piece::Pawn).has(on_file(pawn))
            || self.occupied().has(sq)
            || self.occupied().has(on_file(start))
        {
            return Err(format!("no pawn just passed {sq}"));
        }
        self.offer_en_passant(sq);
        Ok(())
    }
}

/// Writes FEN.
impl fmt::Display for Position {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for rank in (0..8).rev() {
            let mut empty = 0;
            for file in 0..8 {
                let sq = Square::new(file, rank);
                let Some(piece) = self.piece_on(sq) else {
                    empty += 1;
                    continue;
                };
                if empty > 0 {
                    write!(f, "{empty}")?;
                    empty = 0;
                }
                let white = self.colors(Color::White).has(sq);
                let letter = piece.letter();
                write!(f, "{}", if white { letter.to_ascii_uppercase() } else { letter })?;
            }
            if empty > 0 {
                write!(f, "{empty}")?;
            }
            write!(f, "{}", if rank > 0 { "/" } else { " " })?;
        }
        write!(f, "{} ", if self.side == Color::White { "w" } else { "b" })?;
        for (i, letter) in CASTLING_LETTERS.into_iter().enumerate() {
            if self.castling & (1 << i) != 0 {
                write!(f, "{letter}")?;
            }
        }
        if self.castling == 0 {
            write!(f, "-")?;
        }
        match self.en_passant {
            Some(sq) => write!(f, " {sq}")?,
            None => write!(f, " -")?,
        }
        write!(f, " {} {}", self.halfmove_clock, self.fullmove_number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(fen: &str, moves: &str) -> Position {
        let mut position: Position = fen.parse().unwrap();
        for mv in moves.split_whitespace() {
            position.play(mv.parse().unwrap());
        }
        position
    }

    #[test]
    fn plays_special_moves() {
        let castling = "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 3 1";
        for (fen, moves, want) in [
            (castling, "e1g1 e8c8", "2kr3r/8/8/8/8/8/8/R4RK1 w - - 5 2"),
            (castling, "a1a8", "R3k2r/8/8/8/8/8/8/4K2R b Kk - 0 1"),
            ("7k/P7/8/8/8/8/8/K7 w - - 0 1", "a7a8n", "N6k/8/8/8/8/8/8/K7 b - - 0 1"),
            (START_FEN, "e2e4 a7a6 e4e5 d7d5 e5d6",
                "rnbqkbnr/1pp1pppp/p2P4/8/8/8/PPPP1PPP/RNBQKBNR b KQkq - 0 3"),
        ] {
            assert_eq!(after(fen, moves).to_string(), want);
        }
    }

    #[test]
    fn en_passant_square_needs_a_legal_capture() {
        // No pawn can capture; one can; the only one is pinned along the rank.
        assert_eq!(after(START_FEN, "e2e4").en_passant(), None);
        assert_eq!(after(START_FEN, "e2e4 a7a6 e4e5 d7d5").en_passant(), "d6".parse().ok());
        assert_eq!(after("8/8/8/8/k2p3R/8/4P3/4K3 w - - 0 1", "e2e4").en_passant(), None);
    }

    #[test]
    fn null_move_only_passes_the_turn() {
        let usable = "4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1";
        let next = after(usable, "").null_move().unwrap();
        assert_eq!(next, "4k3/8/8/3pP3/8/8/8/4K3 b - - 1 1".parse().unwrap());
        // It finds the pins of the other side.
        let pinned = "4k3/4n3/8/8/8/8/8/K3R3 w - - 0 1";
        assert_eq!(after(pinned, "").null_move().unwrap().pinned().len(), 1);
        assert!(after("4k3/8/8/8/8/8/8/K3R3 b - - 0 1", "").null_move().is_none());
    }

    #[test]
    fn hash_ignores_move_order_and_counters() {
        let a = after(START_FEN, "g1f3 g8f6 b1c3 b8c6");
        let b = after(START_FEN, "b1c3 b8c6 g1f3 g8f6 f3g1 f6g8 g1f3 g8f6");
        assert_eq!(a.hash(), b.hash());
        assert_ne!(a.hash(), after(START_FEN, "g1f3 g8f6 b1c3").hash());
        // Same pieces, but White can no longer castle.
        assert_ne!(a.hash(), after(START_FEN, "g1f3 g8f6 b1c3 b8c6 h1g1 a7a6 g1h1 a6a5").hash());
    }

    #[test]
    fn pawn_hash_knows_only_the_pawns() {
        let slow = |position: &Position| {
            let mut hash = 0;
            for color in [Color::White, Color::Black] {
                for sq in position.colored_pieces(color, Piece::Pawn) {
                    hash ^= KEYS.pieces[color as usize][Piece::Pawn as usize][sq.index()];
                }
            }
            hash
        };
        // Every kind of move that changes the pawns: a push, a capture by a pawn and of a
        // pawn, en passant, and a promotion with and without a capture.
        for (fen, moves) in [
            (START_FEN, "e2e4 d7d5 e4d5 d8d5 b1c3 d5d2 c1d2 g8f6"),
            (START_FEN, "e2e4 a7a6 e4e5 d7d5 e5d6 e8d7"),
            ("1n5k/P7/8/8/8/8/p7/7K w - - 0 1", "a7b8q h8h7 h1h2 a2a1n"),
        ] {
            let mut position: Position = fen.parse().unwrap();
            for mv in moves.split(' ') {
                position.play(mv.parse().unwrap());
                assert_eq!(position.pawn_hash(), slow(&position), "{fen} {mv}");
            }
        }
        // Other pieces, the side to move and castling rights do not matter.
        let start = Position::default().pawn_hash();
        assert_eq!(after(START_FEN, "g1f3 g8f6 h1g1").pawn_hash(), start);
        assert_eq!(Position::default().null_move().unwrap().pawn_hash(), start);
        // The squares and the colours do.
        let hash = |fen| after(fen, "").pawn_hash();
        assert_ne!(after(START_FEN, "e2e3").pawn_hash(), start);
        assert_ne!(hash("4k3/8/8/8/4P3/8/8/4K3 w - - 0 1"), hash("4k3/8/8/8/4p3/8/8/4K3 w - - 0 1"));
        assert_eq!(hash("4k3/8/8/8/8/8/8/4K3 w - - 0 1"), 0);
    }

    #[test]
    fn piece_hashes_know_the_other_pieces_of_one_colour() {
        let slow = |position: &Position, color: Color| {
            let mut hash = 0;
            for sq in position.colors(color) & !position.pieces(Piece::Pawn) {
                let piece = position.piece_on(sq).unwrap();
                hash ^= KEYS.pieces[color as usize][piece as usize][sq.index()];
            }
            hash
        };
        let check = |position: &Position, what: &str| {
            for color in [Color::White, Color::Black] {
                assert_eq!(position.piece_hash(color), slow(position, color), "{position} {what}");
            }
        };
        // Every kind of move: captures, en passant, castling to both sides, and promotions
        // with and without a capture. After each of them also a null move.
        for (fen, moves) in [
            (START_FEN, "e2e4 d7d5 e4d5 d8d5 b1c3 d5d2 c1d2 g8f6 f1d3 g7g6 g1f3 f8g7 e1g1 e8g8"),
            (START_FEN, "e2e4 a7a6 e4e5 d7d5 e5d6 e8d7"),
            ("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1", "e1g1 e8c8 a1a7 d8d1 f1d1"),
            ("r3k2r/8/8/8/8/8/8/R3K2R b KQkq - 0 1", "e8g8 e1c1 f8f1 d1f1"),
            ("1n5k/P7/8/8/8/8/p7/7K w - - 0 1", "a7b8q h8h7 h1h2 a2a1n"),
        ] {
            let mut position: Position = fen.parse().unwrap();
            check(&position, "at the start");
            for mv in moves.split(' ') {
                assert!(position.is_legal(mv.parse().unwrap()), "{fen} {mv}");
                position.play(mv.parse().unwrap());
                check(&position, mv);
                if let Some(next) = position.null_move() {
                    check(&next, "after a null move");
                }
            }
        }
        // Pawns and the pieces of the other colour do not matter.
        let start = Position::default();
        let moved = after(START_FEN, "e2e4 g8f6");
        assert_eq!(moved.piece_hash(Color::White), start.piece_hash(Color::White));
        assert_ne!(moved.piece_hash(Color::Black), start.piece_hash(Color::Black));
        // The two colours are told apart.
        assert_ne!(start.piece_hash(Color::White), start.piece_hash(Color::Black));
    }

    #[test]
    fn rejects_invalid_fens() {
        for fen in [
            "",
            "8/8/8/8/8/8/8/8 w - - 0 1",
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP w KQkq - 0 1",
            "rnbqkbnr/pppppppp/9/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            "rnbqkbnr/ppppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR x KQkq - 0 1",
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkx - 0 1",
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq e3 0 1",
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - x 1",
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1 1",
            "4k3/8/8/8/8/8/8/4K3 w K - 0 1",
            "P3k3/8/8/8/8/8/8/4K3 w - - 0 1",
            "4k3/4R3/8/8/8/8/8/4K3 w - - 0 1",
        ] {
            assert!(fen.parse::<Position>().is_err(), "{fen}");
        }
    }
}
