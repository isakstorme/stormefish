//! A game against the engine for a board page: replays the moves so far and
//! answers with the position as JSON, or with the engine's move. Used by
//! `examples/play.rs` and the WebAssembly build in `wasm/`.

use std::time::Duration;

use cozy_chess::util::{display_san_move, display_uci_move, parse_uci_move};
use cozy_chess::{Board, Color, GameStatus};

use crate::book::Book;
use crate::eval::insufficient_material;
use crate::search::{Searcher, all_moves};
use crate::time::Limits;

pub struct Game {
    pub board: Board,
    /// Hashes of all positions before the current one.
    pub earlier: Vec<u64>,
    /// The moves so far in standard notation.
    pub sans: Vec<String>,
}

/// Replays comma-separated UCI moves from the start position; `None` if one
/// is illegal.
pub fn replay(moves: &str) -> Option<Game> {
    let mut game = Game { board: Board::default(), earlier: Vec::new(), sans: Vec::new() };
    for text in moves.split(',').filter(|m| !m.is_empty()) {
        let mv = parse_uci_move(&game.board, text).ok().filter(|&m| game.board.is_legal(m))?;
        game.sans.push(display_san_move(&game.board, mv).to_string());
        game.earlier.push(game.board.hash_without_ep());
        game.board.play(mv);
    }
    Some(game)
}

impl Game {
    /// The result ("1-0", "0-1", "1/2-1/2" or "*") and how it came about.
    pub fn result(&self) -> (&'static str, &'static str) {
        let key = self.board.hash_without_ep();
        match self.board.status() {
            GameStatus::Won if self.board.side_to_move() == Color::White => {
                ("0-1", "Checkmate, Black wins")
            }
            GameStatus::Won => ("1-0", "Checkmate, White wins"),
            GameStatus::Drawn if all_moves(&self.board).is_empty() => {
                ("1/2-1/2", "Draw by stalemate")
            }
            GameStatus::Drawn => ("1/2-1/2", "Draw by the fifty-move rule"),
            _ if insufficient_material(&self.board) => ("1/2-1/2", "Draw, not enough material"),
            _ if self.earlier.iter().filter(|&&k| k == key).count() >= 2 => {
                ("1/2-1/2", "Draw by repetition")
            }
            _ => ("*", ""),
        }
    }

    /// The position, legal moves, result and move list, as JSON for a board page.
    pub fn json(&self) -> String {
        let quote = |items: Vec<String>| {
            items.iter().map(|s| format!("\"{s}\"")).collect::<Vec<_>>().join(",")
        };
        let (result, text) = self.result();
        let legal = if result == "*" { all_moves(&self.board) } else { Vec::new() };
        let legal = legal.iter().map(|&m| display_uci_move(&self.board, m).to_string()).collect();
        format!(
            r#"{{"fen":"{}","check":{},"result":"{result}","text":"{text}","legal":[{}],"sans":[{}]}}"#,
            self.board,
            !self.board.checkers().is_empty(),
            quote(legal),
            quote(self.sans.clone())
        )
    }

    /// The engine's move as `{"move":"e2e4"}`: a book move, or a search of
    /// `ms` milliseconds (clamped to 10 ms to 60 s). Empty if the game is over.
    pub fn engine_json(&self, searcher: &mut Searcher, book: &Book, ms: u64) -> String {
        let limits = Limits {
            movetime: Some(Duration::from_millis(ms.clamp(10, 60_000))),
            ..Default::default()
        };
        let mv = book
            .pick(&self.board)
            .or_else(|| searcher.search(&self.board, &self.earlier, &limits).map(|r| r.0));
        let mv = mv.map(|m| display_uci_move(&self.board, m).to_string()).unwrap_or_default();
        format!(r#"{{"move":"{mv}"}}"#)
    }
}
