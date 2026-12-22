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
        self.to.len() + 3 * self.promotes().len()
    }

    pub fn moves(self) -> impl Iterator<Item = Move> {
        let promotes = self.promotes();
        let normal = self.to & !promotes;
        let mv = move |to, promotion| Move { from: self.from, to, promotion };
        promotes
            .flat_map(move |to| Piece::PROMOTIONS.into_iter().map(move |p| mv(to, Some(p))))
            .chain(normal.map(move |to| mv(to, None)))
    }
}

impl Position {
    /// Calls `visit` with the legal moves of each piece that has any.
    pub fn generate_moves(&self, mut visit: impl FnMut(PieceMoves)) {
        let mut visit = |piece, from, to: BitBoard| {
            if !to.is_empty() {
                visit(PieceMoves { piece, from, to });
            }
        };
        let us = self.side_to_move();
        let ours = self.colors(us);
        let occupied = self.occupied();
        let king = self.king(us);
        visit(Piece::King, king, self.king_targets(king));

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
        for piece in [Piece::Pawn, Piece::Knight, Piece::Bishop, Piece::Rook, Piece::Queen] {
            for from in self.colored_pieces(us, piece) {
                let mut to = allowed
                    & match piece {
                        Piece::Pawn => self.pawn_targets(from),
                        Piece::Knight => attacks::knight(from),
                        Piece::Bishop => attacks::bishop(from, occupied),
                        Piece::Rook => attacks::rook(from, occupied),
                        _ => attacks::bishop(from, occupied) | attacks::rook(from, occupied),
                    };
                if self.pinned().has(from) {
                    to &= attacks::line(king, from);
                }
                if piece == Piece::Pawn {
                    to |= self.en_passant_target(from);
                }
                visit(piece, from, to);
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

    fn en_passant_target(&self, from: Square) -> BitBoard {
        match self.en_passant() {
            Some(to)
                if attacks::pawn(self.side_to_move(), from).has(to)
                    && self.en_passant_is_safe(from, to) =>
            {
                BitBoard::from_square(to)
            }
            _ => BitBoard::EMPTY,
        }
    }

    fn king_targets(&self, king: Square) -> BitBoard {
        let us = self.side_to_move();
        // Without the king itself, or it would hide the squares behind it from
        // the piece giving check.
        let others = self.occupied() ^ BitBoard::from_square(king);
        let safe = |sq| (self.attackers(sq, others) & self.colors(!us)).is_empty();
        let mut targets = BitBoard::EMPTY;
        for to in attacks::king(king) & !self.colors(us) {
            if safe(to) {
                targets |= BitBoard::from_square(to);
            }
        }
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
                && safe(on_file(to_file))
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
