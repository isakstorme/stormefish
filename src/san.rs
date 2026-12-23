//! Standard algebraic notation, as in PGN files: Nf3, exd5, O-O, e8=Q+.

use crate::movegen::Status;
use crate::position::Position;
use crate::types::{Move, Piece};

/// Writes a move, which must be legal.
pub fn to_san(position: &Position, mv: Move) -> String {
    let mut next = position.clone();
    next.play(mv);
    let suffix = match next.status() {
        Status::Won => "#",
        _ if !next.checkers().is_empty() => "+",
        _ => "",
    };
    without_suffix(position, mv, &position.legal_moves()) + suffix
}

/// Finds the legal move with this name. The signs for check and mate may be left
/// out.
pub fn parse_san(position: &Position, text: &str) -> Option<Move> {
    let text = text.trim_end_matches(['+', '#']);
    let legal = position.legal_moves();
    legal.iter().copied().find(|&mv| without_suffix(position, mv, &legal) == text)
}

/// The move without the sign for check or mate.
fn without_suffix(position: &Position, mv: Move, legal: &[Move]) -> String {
    let piece = position.piece_on(mv.from).expect("no piece to move");
    let captures = if position.is_capture(mv) { "x" } else { "" };
    let file = &mv.from.to_string()[..1];
    let rank = &mv.from.to_string()[1..];
    if piece == Piece::King && mv.from.file().abs_diff(mv.to.file()) == 2 {
        return if mv.to.file() == 6 { "O-O" } else { "O-O-O" }.into();
    }
    if piece == Piece::Pawn {
        let from = if captures.is_empty() { "" } else { file };
        let promotion = mv.promotion.map_or(String::new(), |p| format!("={}", upper(p)));
        return format!("{from}{captures}{}{promotion}", mv.to);
    }
    // Other pieces of the same type that could go to the same square.
    let rivals = || {
        legal.iter().filter(|m| {
            m.to == mv.to && m.from != mv.from && position.piece_on(m.from) == Some(piece)
        })
    };
    let from = if rivals().next().is_none() {
        String::new()
    } else if rivals().all(|m| m.from.file() != mv.from.file()) {
        file.into()
    } else if rivals().all(|m| m.from.rank() != mv.from.rank()) {
        rank.into()
    } else {
        mv.from.to_string()
    };
    format!("{}{from}{captures}{}", upper(piece), mv.to)
}

fn upper(piece: Piece) -> char {
    piece.letter().to_ascii_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_and_reads_san() {
        let busy = "3k2n1/7P/Q3p3/4BPp1/Q1Q4q/8/5B2/R3K2R w KQ g6 0 1";
        for (fen, mv, san) in [
            (busy, "e1g1", "O-O"),
            (busy, "e1c1", "O-O-O+"),
            (busy, "a6d6", "Qd6#"),
            (busy, "a6c8", "Qac8+"),
            (busy, "a6c6", "Q6c6"),
            (busy, "a4c6", "Qa4c6"),
            (busy, "h7g8n", "hxg8=N"),
            (busy, "h7h8q", "h8=Q"),
            (busy, "f5f6", "f6"),
            ("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1", "e5d6", "exd6"),
        ] {
            let position: Position = fen.parse().unwrap();
            let mv: Move = mv.parse().unwrap();
            assert_eq!(to_san(&position, mv), san);
            assert_eq!(parse_san(&position, san), Some(mv));
        }
        let start = Position::default();
        assert_eq!(parse_san(&start, "Nf3").unwrap().to_string(), "g1f3");
        for text in ["", "e5", "Nd2", "O-O", "Nf3x"] {
            assert_eq!(parse_san(&start, text), None, "{text}");
        }
    }
}
