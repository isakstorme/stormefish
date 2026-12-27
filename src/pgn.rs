//! Reads games from PGN files, such as exports from Lichess or its database.

use std::collections::HashMap;
use std::io::{self, BufRead};

#[derive(Default)]
pub struct Game {
    tags: HashMap<String, String>,
    movetext: String,
}

impl Game {
    /// The value of a tag such as `White`, or nothing if the game does not have it.
    pub fn tag(&self, name: &str) -> &str {
        self.tags.get(name).map_or("", String::as_str)
    }

    /// Whether it is normal chess from the first position.
    pub fn is_standard(&self) -> bool {
        matches!(self.tag("Variant"), "" | "Standard") && !self.tags.contains_key("FEN")
    }

    /// Lichess's definition: under 30 seconds, counting 40 moves of increment.
    /// Openings at that speed are mostly premoves.
    pub fn is_ultrabullet(&self) -> bool {
        let parsed = self
            .tag("TimeControl")
            .split_once('+')
            .and_then(|(base, inc)| Some((base.parse::<u32>().ok()?, inc.parse::<u32>().ok()?)));
        parsed.is_some_and(|(base, inc)| base + 40 * inc < 30)
    }

    /// The moves of both sides, for `parse_san`, without comments and variations.
    pub fn moves(&self) -> Vec<String> {
        strip_comments(&self.movetext)
            .split_whitespace()
            .map(|t| t.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.'))
            .map(|t| t.trim_end_matches(['!', '?']))
            .filter(|t| t.starts_with(|c: char| c.is_ascii_alphabetic()))
            .map(str::to_owned)
            .collect()
    }
}

/// Calls `visit` for every game, one at a time, so the input can be larger than the memory.
pub fn read_games(input: impl BufRead, mut visit: impl FnMut(&Game)) -> io::Result<()> {
    let mut game = Game::default();
    for line in input.lines() {
        let line = line?;
        if line.starts_with('[') && line.ends_with(']') {
            // A tag after movetext starts the next game.
            if !game.movetext.trim().is_empty() {
                visit(&game);
                game = Game::default();
            }
            if let Some((name, value)) = line[1..line.len() - 1].split_once(' ') {
                game.tags.insert(name.to_owned(), value.trim_matches('"').to_owned());
            }
        } else {
            game.movetext += &line;
            game.movetext.push(' ');
        }
    }
    if !game.movetext.trim().is_empty() {
        visit(&game);
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_games() {
        let pgn = "[White \"A B\"]\n[TimeControl \"15+0\"]\n\n\
                   1. e4 { [%clk 0:03:00] } 1... c5?! (1... e5 2. Nf3)\n2. Nf3 $1 1-0\n\n\
                   [White \"C\"]\n[FEN \"x\"]\n\n1.d4 *\n";
        let mut games = Vec::new();
        let mut visit = |game: &Game| {
            let white = game.tag("White").to_owned();
            games.push((white, game.is_standard(), game.is_ultrabullet(), game.moves().join(" ")));
        };
        read_games(pgn.as_bytes(), &mut visit).unwrap();
        assert_eq!(games.len(), 2);
        assert_eq!(games[0], ("A B".into(), true, true, "e4 c5 Nf3".into()));
        assert_eq!(games[1], ("C".into(), false, false, "d4".into()));
    }
}
