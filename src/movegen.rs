//! Generates the legal moves of a position.
//!
//! Every move is legal from the start, so none has to be played to find out
//! whether it leaves the king in check. Three facts take care of that:
//!
//! - in check, a move must capture the checking piece or step in its way;
//! - a pinned piece may only move along the line through its king;
//! - the king may not step onto an attacked square.
//!
//! En passant is checked separately, because it takes two pieces off a line.

use crate::attacks;
use crate::bitboard::BitBoard;
use crate::position::{KINGSIDE, Position, QUEENSIDE};
use crate::types::{Color, Move, Piece, Square};

/// All the moves of one piece.
#[derive(Clone, Copy, Debug)]
pub struct PieceMoves {
    pub piece: Piece,
    pub from: Square,
    pub to: BitBoard,
}

impl PieceMoves {
    fn promotes(&self) -> BitBoard {
        match self.piece {
            Piece::Pawn => self.to & (BitBoard::rank(0) | BitBoard::rank(7)),
            _ => BitBoard::EMPTY,
        }
    }

    /// The number of moves. Each promotion counts as four.
    pub fn count(&self) -> usize {
        let promotes = self.promotes();
        if promotes.is_empty() { self.to.len() } else { self.to.len() + 3 * promotes.len() }
    }

    pub fn moves(self) -> Moves {
        Moves { from: self.from, to: self.to, promotes: self.promotes(), next_promotion: 0 }
    }
}

/// Iterates over the moves of one piece.
pub struct Moves {
    from: Square,
    to: BitBoard,
    promotes: BitBoard,
    /// Index in `Piece::PROMOTIONS`, for the first square of `to`.
    next_promotion: usize,
}

impl Iterator for Moves {
    type Item = Move;

    fn next(&mut self) -> Option<Move> {
        let to = self.to.first()?;
        let mut promotion = None;
        if self.promotes.has(to) {
            promotion = Some(Piece::PROMOTIONS[self.next_promotion]);
            self.next_promotion = (self.next_promotion + 1) % 4;
        }
        if self.next_promotion == 0 {
            self.to.next();
        }
        Some(Move { from: self.from, to, promotion })
    }
}

/// Whether a game goes on. `Won` is for the side that just moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ongoing,
    Won,
    Drawn,
}

impl Position {
    /// Checkmate, stalemate and the fifty-move rule. Repetition and insufficient
    /// material are not included.
    pub fn status(&self) -> Status {
        let mut can_move = false;
        self.generate_moves(|_| can_move = true);
        match (can_move, self.checkers().is_empty()) {
            (true, _) if self.halfmove_clock() < 100 => Status::Ongoing,
            (false, false) => Status::Won,
            _ => Status::Drawn,
        }
    }

    /// Reads a move in UCI notation, if it is legal.
    pub fn parse_move(&self, text: &str) -> Option<Move> {
        text.parse().ok().filter(|&mv| self.is_legal(mv))
    }

    /// Calls `visit` with the legal moves of each piece that has any. En passant
    /// comes in a call of its own.
    pub fn generate_moves(&self, mut visit: impl FnMut(PieceMoves)) {
        let us = self.side_to_move();
        let ours = self.colors(us);
        let occupied = self.occupied();
        let king = self.king(us);
        let to = self.king_targets(king);
        if !to.is_empty() {
            visit(PieceMoves { piece: Piece::King, from: king, to });
        }

        // Where the other pieces may go.
        let mut checkers = self.checkers();
        let allowed = match (checkers.next(), checkers.next()) {
            (None, _) => !ours,
            (Some(checker), None) => {
                attacks::between(king, checker) | BitBoard::from_square(checker)
            }
            // Only the king can answer two checks.
            _ => return,
        };
        self.visit_pieces(Piece::Pawn, allowed, &mut visit, |from| self.pawn_targets(from));
        if let Some(to) = self.en_passant() {
            for from in attacks::pawn(!us, to) & self.colored_pieces(us, Piece::Pawn) {
                if self.en_passant_is_safe(from, to) {
                    visit(PieceMoves { piece: Piece::Pawn, from, to: BitBoard::from_square(to) });
                }
            }
        }
        self.visit_pieces(Piece::Knight, allowed, &mut visit, attacks::knight);
        self.visit_pieces(Piece::Bishop, allowed, &mut visit, |from| attacks::bishop(from, occupied));
        self.visit_pieces(Piece::Rook, allowed, &mut visit, |from| attacks::rook(from, occupied));
        self.visit_pieces(Piece::Queen, allowed, &mut visit, |from| {
            attacks::bishop(from, occupied) | attacks::rook(from, occupied)
        });
    }

    /// Visits the pieces of one type, given where they could go on their own.
    fn visit_pieces(
        &self,
        piece: Piece,
        allowed: BitBoard,
        visit: &mut impl FnMut(PieceMoves),
        targets: impl Fn(Square) -> BitBoard,
    ) {
        let us = self.side_to_move();
        for from in self.colored_pieces(us, piece) {
            let mut to = targets(from) & allowed;
            if self.pinned().has(from) {
                to &= attacks::line(self.king(us), from);
            }
            if !to.is_empty() {
                visit(PieceMoves { piece, from, to });
            }
        }
    }

    pub fn legal_moves(&self) -> Vec<Move> {
        let mut moves = Vec::with_capacity(64);
        self.generate_moves(|set| moves.extend(set.moves()));
        moves
    }

    pub fn is_legal(&self, mv: Move) -> bool {
        let mut legal = false;
        self.generate_moves(|set| legal |= set.from == mv.from && set.moves().any(|m| m == mv));
        legal
    }

    /// Pushes and normal captures of a pawn, ignoring checks and pins.
    fn pawn_targets(&self, from: Square) -> BitBoard {
        let us = self.side_to_move();
        let free = !self.occupied();
        let push = |set: BitBoard| match us {
            Color::White => BitBoard(set.0 << 8) & free,
            Color::Black => BitBoard(set.0 >> 8) & free,
        };
        let one = push(BitBoard::from_square(from));
        let at_home = from.rank() == if us == Color::White { 1 } else { 6 };
        let two = if at_home { push(one) } else { BitBoard::EMPTY };
        one | two | (attacks::pawn(us, from) & self.colors(!us))
    }

    fn king_targets(&self, king: Square) -> BitBoard {
        let us = self.side_to_move();
        let steps = attacks::king(king) & !self.colors(us);
        // Castling needs the square next to the king too, so nothing is missed.
        if steps.is_empty() {
            return steps;
        }
        // Without the king itself, or it would hide the squares behind it from
        // the piece giving check.
        let others = self.occupied() ^ BitBoard::from_square(king);
        let attacked = self.attacked_by(!us, others);
        let mut targets = steps & !attacked;
        if !self.checkers().is_empty() {
            return targets;
        }
        for (wing, rook_file, step_file, to_file) in [(KINGSIDE, 7, 5, 6), (QUEENSIDE, 0, 3, 2)] {
            if !self.can_castle(us, wing) {
                continue;
            }
            let on_file = |file| Square::new(file, king.rank());
            let path = attacks::between(king, on_file(rook_file));
            // The king passes the square next to it, which must be safe too.
            if (path & self.occupied()).is_empty()
                && targets.has(on_file(step_file))
                && !attacked.has(on_file(to_file))
            {
                targets |= BitBoard::from_square(on_file(to_file));
            }
        }
        targets
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_of_finished_games() {
        for (fen, want) in [
            ("7k/5KQ1/8/8/8/8/8/8 b - - 0 1", Status::Won),
            ("7k/5K2/6Q1/8/8/8/8/8 b - - 0 1", Status::Drawn),
            ("7k/8/8/8/8/8/8/K6R b - - 99 80", Status::Ongoing),
            ("7k/8/8/8/8/8/8/K5R1 b - - 100 80", Status::Drawn),
            // Checkmate comes before the fifty-move rule.
            ("7k/5KQ1/8/8/8/8/8/8 b - - 100 80", Status::Won),
        ] {
            assert_eq!(fen.parse::<Position>().unwrap().status(), want, "{fen}");
        }
    }

    #[test]
    fn legal_moves_of_tricky_positions() {
        for (fen, want) in [
            // Checkmate and stalemate.
            ("7k/5KQ1/8/8/8/8/8/8 b - - 0 1", ""),
            ("7k/5K2/6Q1/8/8/8/8/8 b - - 0 1", ""),
            // The king may not step back along the line of the check.
            ("8/8/8/8/r2K4/8/8/7k w - - 0 1", "d4c3 d4d3 d4e3 d4c5 d4d5 d4e5"),
            // A pinned rook stays on its line.
            ("4r2k/8/8/8/8/4R3/4K3/8 w - - 0 1",
                "e2d1 e2e1 e2f1 e2d2 e2f2 e2d3 e2f3 e3e4 e3e5 e3e6 e3e7 e3e8"),
            // En passant would open the rank to the rook.
            ("8/8/8/K2pP2r/8/8/8/7k w - d6 0 1", "a5a4 a5b4 a5b5 a5a6 a5b6 e5e6"),
            // Castling through an attacked square is not allowed; b1 may be attacked.
            ("1r3r1k/8/8/8/8/8/P2PP2P/R3K2R w KQ - 0 1",
                "e1d1 e1c1 a1b1 a1c1 a1d1 h1g1 h1f1 a2a3 a2a4 d2d3 d2d4 e2e3 e2e4 h2h3 h2h4"),
        ] {
            let position: Position = fen.parse().unwrap();
            let sorted = |mut moves: Vec<String>| {
                moves.sort();
                moves
            };
            let got = sorted(position.legal_moves().iter().map(Move::to_string).collect());
            assert_eq!(got, sorted(want.split_whitespace().map(String::from).collect()), "{fen}");
            assert!(got.iter().all(|mv| position.is_legal(mv.parse().unwrap())));
        }
    }
}
