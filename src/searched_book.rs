//! A book of positions that Stormefish has searched in advance, to save time in the
//! opening. `examples/build_book.rs` makes it, and the UCI option `BookFile` plays from it.
//!
//! The file is plain text. The first line is `FORMAT`, and other lines that start with `#`
//! are comments. The rest is one position per line:
//! `<position><TAB><uci move>:<score> <uci move>:<score> ...`
//! where the position is the first four FEN fields, and the scores are centipawns for the
//! side to move. All moves in the file are good enough to play, the best one first.

use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};

use crate::position::Position;
use crate::types::Move;

pub const FORMAT: &str = "# Stormefish searched book, version 1";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchedBook {
    positions: HashMap<String, Vec<(Move, i32)>>,
}

impl SearchedBook {
    pub fn load(path: &str) -> Result<Self, String> {
        Self::parse(&std::fs::read_to_string(path).map_err(|e| e.to_string())?)
    }

    /// Reads a whole book. One wrong line makes it fail, since the others may then be
    /// wrong too.
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.lines().next() != Some(FORMAT) {
            return Err(format!("the first line is not \"{FORMAT}\""));
        }
        let mut book = Self::default();
        for (i, line) in text.split_inclusive('\n').enumerate() {
            if !line.starts_with('#') {
                book.add_line(line).map_err(|e| format!("line {}: {e}", i + 1))?;
            }
        }
        Ok(book)
    }

    fn add_line(&mut self, line: &str) -> Result<(), String> {
        let line = line.strip_suffix('\n').ok_or("the end is missing")?;
        let (position, moves) = line.split_once('\t').ok_or("no tab after the position")?;
        let board: Position =
            format!("{position} 0 1").parse().map_err(|e| format!("invalid position: {e}"))?;
        if key(&board) != position {
            return Err("the position is not written as expected".into());
        }
        let read = |text: &str| {
            let (mv, score) = text.split_once(':')?;
            Some((board.parse_move(mv)?, score.parse().ok()?))
        };
        let moves = moves
            .split(' ')
            .map(|text| read(text).ok_or(format!("invalid move or score {text:?}")))
            .collect::<Result<_, _>>()?;
        if self.insert(&board, moves).is_some() {
            return Err("the position is in the book twice".into());
        }
        Ok(())
    }

    /// The line for one position in the file.
    pub fn line(board: &Position, moves: &[(Move, i32)]) -> String {
        let moves: Vec<String> = moves.iter().map(|(mv, score)| format!("{mv}:{score}")).collect();
        format!("{}\t{}\n", key(board), moves.join(" "))
    }

    pub fn insert(&mut self, board: &Position, moves: Vec<(Move, i32)>) -> Option<Vec<(Move, i32)>> {
        self.positions.insert(key(board), moves)
    }

    pub fn get(&self, board: &Position) -> Option<&[(Move, i32)]> {
        self.positions.get(&key(board)).map(Vec::as_slice)
    }

    pub fn len(&self) -> usize {
        self.positions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.positions.is_empty()
    }

    /// Picks one of the moves at random, with its score. `game` holds the hash of every
    /// earlier position in the game.
    ///
    /// The scores do not know the game, so a repetition is left to the search, which counts
    /// it as a draw and can still choose it when the position is bad. This is so when the
    /// position itself has been on the board before, and for moves that repeat one.
    pub fn pick(&self, board: &Position, game: &[u64]) -> Option<(Move, i32)> {
        if game.contains(&board.hash()) {
            return None;
        }
        let mut moves = self.get(board)?.to_vec();
        moves.retain(|&(mv, _)| {
            let mut next = board.clone();
            next.play(mv);
            !game.contains(&next.hash())
        });
        (!moves.is_empty()).then(|| moves[random(moves.len() as u64) as usize])
    }
}

/// A random number below `end`.
fn random(end: u64) -> u64 {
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

    const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq -";

    fn book(lines: &str) -> Result<SearchedBook, String> {
        SearchedBook::parse(&format!("{FORMAT}\n# note\n{lines}"))
    }

    #[test]
    fn a_line_is_read_back_unchanged() {
        let board = Position::default();
        let moves = vec![("e2e4".parse().unwrap(), 31), ("d2d4".parse().unwrap(), -4)];
        let line = SearchedBook::line(&board, &moves);
        assert_eq!(line, format!("{START}\te2e4:31 d2d4:-4\n"));
        assert_eq!(book(&line).unwrap().get(&board), Some(&moves[..]));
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
    fn damaged_books_are_refused() {
        assert_eq!(book("").unwrap().len(), 0);
        assert!(SearchedBook::parse("").is_err());
        assert!(SearchedBook::parse(&format!("{START}\te2e4:31\n")).is_err());
        assert!(SearchedBook::load("no/such/file").is_err());
        for (line, error) in [
            (format!("{START}\te2e4:31"), "the end is missing"),
            (format!("{START}\n"), "no tab"),
            (format!("{START}\t\n"), "invalid move"),
            (format!("{START}\te2e5:31\n"), "invalid move"),
            (format!("{START}\te2e4:x\n"), "invalid move"),
            (format!("{START}\te2e4:31\n").replace('K', "Q"), "invalid position"),
            (format!("{START}\te2e4:31\n").replace("KQkq -", "KQkq e3"), "position"),
            (format!("{START}\te2e4:31\n").repeat(2), "twice"),
            ("\n".into(), "no tab"),
        ] {
            let message = book(&line).unwrap_err();
            assert!(message.contains(error) && message.contains("line "), "{line:?}: {message}");
        }
    }

    #[test]
    fn picks_every_move_sometimes() {
        let book = book(&format!("{START}\te2e4:31 d2d4:30 c2c4:22\n")).unwrap();
        let board = Position::default();
        let picks: Vec<_> = (0..300).map(|_| book.pick(&board, &[]).unwrap()).collect();
        for mv in book.get(&board).unwrap() {
            // About 100 each; fewer than 40 practically never happens.
            assert!(picks.iter().filter(|pick| *pick == mv).count() >= 40, "{mv:?}");
        }
    }

    #[test]
    fn leaves_repetitions_to_the_search() {
        let mut board = Position::default();
        let mut game = Vec::new();
        for mv in ["g1f3", "g8f6", "f3g1"] {
            game.push(board.hash());
            board.play(mv.parse().unwrap());
        }
        let moves = |text: &str| text.split(' ').map(|m| (m.parse().unwrap(), 0)).collect();
        let mut book = SearchedBook::default();
        // f6g8 repeats the first position.
        book.insert(&board, moves("f6g8 d7d5"));
        for _ in 0..30 {
            assert_eq!(book.pick(&board, &game).unwrap().0.to_string(), "d7d5");
        }
        book.insert(&board, moves("f6g8"));
        assert!(book.pick(&board, &[]).is_some());
        assert!(book.pick(&board, &game).is_none());
        // The position itself was on the board before.
        game.push(board.hash());
        book.insert(&board, moves("d7d5"));
        assert!(book.pick(&board, &game).is_none());
    }
}
