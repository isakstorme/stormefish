//! Builds an opening book from a PGN export of one player's games.
//!
//! cargo run --release --bin bookgen -- <games.pgn> <player> <output> [max-ply] [min-games]

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};

use cozy_chess::util::{display_uci_move, parse_san_move};
use cozy_chess::{Board, Color};
use stormefish::book::key;

/// Moves played in less than this share of a position's games are dropped:
/// in fast games those are mostly experiments and mouse slips.
const MIN_SHARE_PERCENT: u64 = 5;

#[derive(Default)]
struct Stats {
    games: u64,
    /// Two per win, one per draw.
    points: u64,
}

#[derive(Default)]
struct Builder {
    player: String,
    max_ply: usize,
    positions: BTreeMap<String, HashMap<String, Stats>>,
    used: u64,
    skipped: u64,
}

impl Builder {
    fn add(&mut self, tags: &HashMap<String, String>, movetext: &str) {
        let tag = |name: &str| tags.get(name).map_or("", String::as_str);
        let is_player = |name: &str| tag(name).eq_ignore_ascii_case(&self.player);
        let us = match (is_player("White"), is_player("Black")) {
            (true, false) => Color::White,
            (false, true) => Color::Black,
            _ => return self.skipped += 1,
        };
        let points = match (tag("Result"), us) {
            ("1-0", Color::White) | ("0-1", Color::Black) => 2,
            ("1/2-1/2", _) => 1,
            ("1-0" | "0-1", _) => 0,
            _ => return self.skipped += 1,
        };
        if !matches!(tag("Variant"), "" | "Standard") || tags.contains_key("FEN") {
            return self.skipped += 1;
        }
        if is_ultrabullet(tag("TimeControl")) {
            return self.skipped += 1;
        }

        let text = strip_comments(movetext);
        let sans = text
            .split_whitespace()
            .map(|t| t.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.'))
            .map(|t| t.trim_end_matches(['!', '?']))
            .filter(|t| t.starts_with(|c: char| c.is_ascii_alphabetic()));
        let mut board = Board::default();
        for san in sans.take(self.max_ply) {
            let Ok(mv) = parse_san_move(&board, san) else {
                eprintln!("warning: cannot read move {san:?} in {}", tag("Site"));
                break;
            };
            if board.side_to_move() == us {
                let uci = display_uci_move(&board, mv).to_string();
                let stats = self.positions.entry(key(&board)).or_default().entry(uci).or_default();
                stats.games += 1;
                stats.points += points;
            }
            board.play(mv);
        }
        self.used += 1;
    }
}

/// Lichess's definition: under 30 seconds, counting 40 moves of increment.
/// Openings at that speed are mostly premoves.
fn is_ultrabullet(time_control: &str) -> bool {
    let parsed = time_control
        .split_once('+')
        .and_then(|(base, inc)| Some((base.parse::<u32>().ok()?, inc.parse::<u32>().ok()?)));
    parsed.is_some_and(|(base, inc)| base + 40 * inc < 30)
}

/// Removes `{...}` comments, `(...)` variations and `$n` glyphs.
fn strip_comments(text: &str) -> String {
    let (mut out, mut brace, mut paren) = (String::new(), false, 0);
    for c in text.chars() {
        match c {
            '}' => brace = false,
            _ if brace => {}
            '{' => brace = true,
            '(' => paren += 1,
            ')' => paren -= 1,
            _ if paren == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [input, player, output, rest @ ..] = args.as_slice() else {
        return Err("usage: bookgen <games.pgn> <player> <output> [max-ply] [min-games]".into());
    };
    let max_ply: usize = rest.first().map_or(Ok(24), |s| s.parse())?;
    let min_games: u64 = rest.get(1).map_or(Ok(3), |s| s.parse())?;

    let mut builder = Builder { player: player.clone(), max_ply, ..Default::default() };
    let (mut tags, mut movetext) = (HashMap::new(), String::new());
    for line in BufReader::new(File::open(input)?).lines() {
        let line = line?;
        if line.starts_with('[') && line.ends_with(']') {
            // A tag after movetext starts the next game.
            if !movetext.trim().is_empty() {
                builder.add(&tags, &movetext);
                tags.clear();
                movetext.clear();
            }
            if let Some((name, value)) = line[1..line.len() - 1].split_once(' ') {
                tags.insert(name.to_owned(), value.trim_matches('"').to_owned());
            }
        } else {
            movetext += &line;
            movetext.push(' ');
        }
    }
    if !movetext.trim().is_empty() {
        builder.add(&tags, &movetext);
    }

    let mut out = BufWriter::new(File::create(output)?);
    writeln!(
        out,
        "# Openings of {player}: {} games, first {max_ply} plies, moves played {min_games}+ times",
        builder.used
    )?;
    writeln!(out, "# Weight = 2 per win + 1 per draw. Generated by bookgen.")?;
    let (mut positions, mut moves) = (0, 0);
    for (key, stats) in &builder.positions {
        let total: u64 = stats.values().map(|s| s.games).sum();
        let mut kept: Vec<_> = stats
            .iter()
            .filter(|(_, s)| {
                s.games >= min_games && s.points > 0 && s.games * 100 >= total * MIN_SHARE_PERCENT
            })
            .collect();
        if kept.is_empty() {
            continue;
        }
        kept.sort_by(|a, b| b.1.points.cmp(&a.1.points).then(a.0.cmp(b.0)));
        let list: Vec<String> = kept.iter().map(|(m, s)| format!("{m}:{}", s.points)).collect();
        writeln!(out, "{key}\t{}", list.join(" "))?;
        positions += 1;
        moves += kept.len();
    }
    out.flush()?;
    println!(
        "{} games used, {} skipped; wrote {positions} positions, {moves} moves",
        builder.used, builder.skipped
    );
    Ok(())
}
