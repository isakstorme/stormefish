//! Opening book: the moves one player chose in each position of their games.
//!
//! The file is plain text, one position per line:
//! `<position><TAB><uci move>:<weight> <uci move>:<weight> ...`
//! where the position is the first four FEN fields. Lines starting with `#`
//! are ignored. `bookgen` writes it and the engine embeds it at compile time.

use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};

use cozy_chess::util::parse_uci_move;
use cozy_chess::{Board, Move};

use crate::eval::ep_square;

const EMBEDDED: &str = include_str!("../book/stormeman.book");

#[derive(Default)]
pub struct Book {
    positions: HashMap<String, Vec<(String, u64)>>,
}

impl Book {
    pub fn embedded() -> Self {
        Self::parse(EMBEDDED)
    }

    pub fn parse(text: &str) -> Self {
        let positions = text
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| l.split_once('\t'))
            .map(|(key, moves)| {
                let moves = moves
                    .split_whitespace()
                    .filter_map(|m| m.split_once(':'))
                    .filter_map(|(mv, w)| Some((mv.to_owned(), w.parse().ok()?)))
                    .collect();
                (key.to_owned(), moves)
            })
            .collect();
        Self { positions }
    }

    pub fn len(&self) -> usize {
        self.positions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.positions.is_empty()
    }

    /// Picks a book move at random, in proportion to the weights.
    pub fn pick(&self, board: &Board) -> Option<Move> {
        let moves: Vec<(Move, u64)> = self
            .positions
            .get(&key(board))?
            .iter()
            .filter_map(|(mv, w)| Some((parse_uci_move(board, mv).ok()?, *w)))
            .filter(|&(mv, _)| board.is_legal(mv))
            .collect();
        let total: u64 = moves.iter().map(|m| m.1).sum();
        if total == 0 {
            return None;
        }
        // RandomState is randomly seeded, which is all the randomness needed here.
        let mut roll = RandomState::new().hash_one(crate::clock::entropy()) % total;
        moves.into_iter().find_map(|(mv, w)| {
            if roll < w {
                return Some(mv);
            }
            roll -= w;
            None
        })
    }
}

/// Board, side, castling rights and en passant square. The latter is only
/// included when the capture is legal, so that transpositions match.
pub fn key(board: &Board) -> String {
    let fen = board.to_string();
    let mut fields = fen.split(' ');
    let mut next = || fields.next().unwrap_or("-");
    let (pieces, side, castling, ep) = (next(), next(), next(), next());
    let ep_legal = ep_square(board).is_some_and(|target| {
        board.generate_moves_for(board.pieces(cozy_chess::Piece::Pawn), |set| set.to.has(target))
    });
    format!("{pieces} {side} {castling} {}", if ep_legal { ep } else { "-" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_only_weighted_legal_moves() {
        let start = Board::default();
        let book = Book::parse(&format!("# note\n{}\te2e4:3 d2d4:0 e2e5:9\n", key(&start)));
        assert_eq!(book.len(), 1);
        for _ in 0..50 {
            assert_eq!(book.pick(&start).unwrap().to_string(), "e2e4");
        }
    }

    #[test]
    fn key_ignores_unusable_en_passant() {
        let mut board = Board::default();
        board.play("e2e4".parse().unwrap());
        assert!(key(&board).ends_with("b KQkq -"));
        let usable: Board = "4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1".parse().unwrap();
        assert!(key(&usable).ends_with("w - d6"));
    }

    #[test]
    fn embedded_book_is_valid() {
        for (key, moves) in &Book::embedded().positions {
            let board: Board = format!("{key} 0 1").parse().unwrap();
            for (mv, _) in moves {
                assert!(board.is_legal(parse_uci_move(&board, mv).unwrap()), "{key} {mv}");
            }
        }
    }
}
