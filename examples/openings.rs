//! Picks realistic openings for `match.rs` from a PGN file on standard
//! input, and writes them to standard output.
//!
//! Use the Lichess database (https://database.lichess.org, CC0). The first part of
//! a month is enough:
//!
//!   curl -r 0-419430399 <month>.pgn.zst | zstdcat |
//!     cargo run --release --example openings -- <stockfish> <count> > openings/lichess.txt
//!
//! These are balanced. For openings in which one side is better, which give fewer draws, add
//! the smallest and largest advantage in centipawns, such as `80 120`.
//!
//! It takes the first 8 to 12 moves of each side from games between strong players,
//! without bullet games. Each position is used once, and only if Stockfish finds
//! the advantage of either side within the limits. A line holds the moves from the starting position. The same input and
//! Stockfish version give the same openings.

use std::collections::HashSet;
use std::io::{self, BufRead, BufReader, Write};
use std::process::{ChildStdin, ChildStdout, Command, Stdio};

use stormefish::searched_book::key;
use stormefish::position::Position;
use stormefish::san::parse_san;

const MIN_RATING: u32 = 2200;
/// Moves of both sides together.
const PLIES: [usize; 5] = [16, 18, 20, 22, 24];
/// The advantage of either side in balanced openings, in centipawns.
const BALANCED: (i32, i32) = (0, 50);
const NODES: u32 = 50_000;

struct Stockfish {
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Stockfish {
    fn start(path: &str) -> io::Result<Stockfish> {
        let mut child =
            Command::new(path).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Ok(Stockfish { input, output })
    }

    /// Centipawns for the side to move, or `None` when a mate is near.
    fn score(&mut self, position: &Position) -> io::Result<Option<i32>> {
        // A new game empties the table, so the result does not depend on the
        // positions before.
        write!(self.input, "ucinewgame\nposition fen {position}\ngo nodes {NODES}\n")?;
        let mut score = None;
        loop {
            let mut line = String::new();
            if self.output.read_line(&mut line)? == 0 {
                return Err(io::Error::other("Stockfish stopped"));
            }
            if line.starts_with("bestmove") {
                return Ok(score);
            }
            let words: Vec<&str> = line.split_whitespace().collect();
            if let Some(i) = words.iter().position(|&w| w == "score") {
                score = if words[i + 1] == "cp" { words[i + 2].parse().ok() } else { None };
            }
        }
    }
}

/// The value of a tag line such as `[WhiteElo "2300"]`.
fn tag<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    line.strip_prefix('[')?.strip_prefix(name)?.strip_prefix(" \"")?.strip_suffix("\"]")
}

/// The first moves of a game and the position after them, if it is long enough.
fn opening(movetext: &str, plies: usize) -> Option<(String, Position)> {
    let mut position = Position::default();
    let mut moves = Vec::new();
    let mut in_comment = false;
    for word in movetext.split_whitespace() {
        if word.starts_with('{') {
            in_comment = true;
        }
        let is_move = !in_comment && word.starts_with(|c: char| c.is_ascii_alphabetic());
        if word.ends_with('}') {
            in_comment = false;
        }
        if !is_move {
            continue;
        }
        let mv = parse_san(&position, word.trim_end_matches(['!', '?']))?;
        moves.push(mv.to_string());
        position.play(mv);
        if moves.len() == plies {
            return Some((moves.join(" "), position));
        }
    }
    None
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (stockfish, count, (min, max)) = match args.as_slice() {
        [stockfish, count] => (stockfish, count, BALANCED),
        [stockfish, count, min, max] => (stockfish, count, (min.parse()?, max.parse()?)),
        _ => return Err("usage: openings <stockfish> <count> [<min> <max>] < games.pgn > openings.txt".into()),
    };
    let count: usize = count.parse()?;
    let mut stockfish = Stockfish::start(stockfish)?;
    let mut out = io::stdout().lock();
    let mut seen = HashSet::new();
    let (mut strong, mut slow_enough) = (0, false);
    let (mut games, mut tried, mut kept) = (0, 0, 0);
    writeln!(out, "# Openings for examples/match.rs, made by examples/openings.rs from the")?;
    writeln!(out, "# Lichess database (https://database.lichess.org, CC0). One side is {min} to {max}")?;
    writeln!(out, "# centipawns better, according to Stockfish.")?;
    for line in io::stdin().lock().lines() {
        let line = line?;
        if let Some(event) = tag(&line, "Event") {
            (strong, slow_enough) = (0, !event.contains("Bullet"));
        }
        for name in ["WhiteElo", "BlackElo"] {
            let rating = tag(&line, name).and_then(|text| text.parse::<u32>().ok());
            strong += rating.is_some_and(|rating| rating >= MIN_RATING) as u32;
        }
        if !line.starts_with("1. ") || strong < 2 || !slow_enough {
            continue;
        }
        games += 1;
        let Some((moves, position)) = opening(&line, PLIES[games % PLIES.len()]) else {
            continue;
        };
        if !seen.insert(key(&position)) || !position.checkers().is_empty() {
            continue;
        }
        tried += 1;
        if stockfish.score(&position)?.is_some_and(|score| (min..=max).contains(&score.abs())) {
            writeln!(out, "{moves}")?;
            kept += 1;
            if kept == count {
                break;
            }
        }
    }
    eprintln!("{games} games of strong players, {tried} positions checked, {kept} kept");
    if kept < count {
        return Err(format!("only {kept} openings; give it more games").into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_moves_between_comments() {
        let text = "1. e4 { [%eval 0.2] [%clk 0:03:00] } 1... c5?! { [%clk 0:03:00] } 2. Nf3 d6 1-0";
        assert_eq!(opening(text, 4).unwrap().0, "e2e4 c7c5 g1f3 d7d6");
        assert!(opening(text, 5).is_none());
        assert_eq!(tag("[WhiteElo \"2300\"]", "WhiteElo"), Some("2300"));
        assert_eq!(tag("[WhiteEloDiff \"2\"]", "WhiteElo"), None);
    }
}
