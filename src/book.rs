//! Opening book: the moves one player chose in each position of their games.
//!
//! The file is plain text, one position per line:
//! `<position><TAB><uci move>:<weight> <uci move>:<weight> ...`
//! where the position is the first four FEN fields. Lines starting with `#`
//! are ignored. `bookgen` writes it and the engine embeds it at compile time.

use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};

use crate::position::Position;
use crate::types::Move;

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

    /// The legal book moves in a position, with their weights.
    pub fn moves(&self, board: &Position) -> Vec<(Move, u64)> {
        let Some(moves) = self.positions.get(&key(board)) else { return Vec::new() };
        moves.iter().filter_map(|(mv, w)| Some((board.parse_move(mv)?, *w))).collect()
    }

    /// Picks a book move at random, in proportion to the weights.
    pub fn pick(&self, board: &Position) -> Option<Move> {
        let moves = self.moves(board);
        let total: u64 = moves.iter().map(|m| m.1).sum();
        if total == 0 {
            return None;
        }
        let mut roll = random(total);
        moves.into_iter().find_map(|(mv, w)| {
            if roll < w {
                return Some(mv);
            }
            roll -= w;
            None
        })
    }
}

/// A random number below `end`.
pub(crate) fn random(end: u64) -> u64 {
    // RandomState is randomly seeded, which is all the randomness needed here.
    RandomState::new().hash_one(0u8) % end
}

/// The first four FEN fields. The en passant square is only there when the capture
/// is legal, so that transpositions match.
pub fn key(board: &Position) -> String {
    let fen = board.to_string();
    fen.split(' ').take(4).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_only_weighted_legal_moves() {
        let start = Position::default();
        let book = Book::parse(&format!("# note\n{}\te2e4:3 d2d4:0 e2e5:9\n", key(&start)));
        assert_eq!(book.len(), 1);
        for _ in 0..50 {
            assert_eq!(book.pick(&start).unwrap().to_string(), "e2e4");
        }
    }

    #[test]
    fn key_ignores_unusable_en_passant() {
        let mut board = Position::default();
        board.play("e2e4".parse().unwrap());
        assert!(key(&board).ends_with("b KQkq -"));
        let usable: Position = "4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1".parse().unwrap();
        assert!(key(&usable).ends_with("w - d6"));
    }

    #[test]
    fn embedded_book_is_valid() {
        for (key, moves) in &Book::embedded().positions {
            let board: Position = format!("{key} 0 1").parse().unwrap();
            for (mv, _) in moves {
                assert!(board.parse_move(mv).is_some(), "{key} {mv}");
            }
        }
    }
}
