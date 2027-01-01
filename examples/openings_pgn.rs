//! Turns openings in the format of `openings/lichess.txt` into a PGN file, for programs
//! such as Cute Chess that do not read moves like g1f3.
//!
//!   cargo run --release --example openings_pgn < openings/lichess.txt > openings.pgn
//!
//! The games stay in the same order, and each is numbered in its `Round` tag.

use std::io;

use stormefish::position::Position;
use stormefish::san::to_san;

/// One line of moves as an unfinished game.
fn to_pgn(line: &str, number: usize) -> Result<String, String> {
    let mut position = Position::default();
    let mut text = format!("[Event \"Opening\"]\n[Round \"{number}\"]\n[Result \"*\"]\n\n");
    for (ply, name) in line.split_whitespace().enumerate() {
        let mv = position.parse_move(name).ok_or_else(|| format!("illegal move {name} in {line:?}"))?;
        if ply % 2 == 0 {
            text += &format!("{}. ", ply / 2 + 1);
        }
        text += &format!("{} ", to_san(&position, mv));
        position.play(mv);
    }
    Ok(text + "*\n")
}

fn main() {
    let text = io::read_to_string(io::stdin()).expect("cannot read the openings");
    for (i, line) in text.lines().filter(|line| !line.starts_with('#')).enumerate() {
        println!("{}", to_pgn(line, i + 1).unwrap_or_else(|e| panic!("{e}")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stormefish::san::parse_san;

    #[test]
    fn writes_every_opening_as_pgn() {
        assert_eq!(
            to_pgn("e2e4 e7e5 g1f3", 7).unwrap(),
            "[Event \"Opening\"]\n[Round \"7\"]\n[Result \"*\"]\n\n1. e4 e5 2. Nf3 *\n"
        );
        assert!(to_pgn("e2e4 e2e4", 1).is_err());
        let text = include_str!("../openings/lichess.txt");
        for line in text.lines().filter(|line| !line.starts_with('#')) {
            let pgn = to_pgn(line, 1).unwrap();
            let moves = pgn.lines().last().unwrap().split(' ').filter(|word| !word.ends_with(['.', '*']));
            let mut position = Position::default();
            let mut played = Vec::new();
            for san in moves {
                let mv = parse_san(&position, san).unwrap();
                played.push(mv.to_string());
                position.play(mv);
            }
            assert_eq!(played.join(" "), line);
            // CCRL allows at most 12 moves for each side from a book.
            assert!(played.len() <= 24, "{line}");
        }
    }
}
