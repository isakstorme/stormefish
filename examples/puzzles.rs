//! Counts how many tactical puzzles the engine solves.
//!
//! cargo run --release --example puzzles -- [ms per move] [threads] [file]
//!
//! A puzzle is solved if the engine finds every move of the solution. Giving
//! checkmate with a different move also counts. See scripts/sample_puzzles.py
//! for where the puzzles come from.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cozy_chess::util::{display_uci_move, parse_uci_move};
use cozy_chess::{Board, GameStatus};
use stormefish::search::Searcher;
use stormefish::time::Limits;

struct Puzzle<'a> {
    id: &'a str,
    fen: &'a str,
    moves: Vec<&'a str>,
    rating: u32,
    themes: &'a str,
}

/// The engine's wrong move and the expected one.
struct Miss {
    played: String,
    expected: String,
}

fn parse(line: &str) -> Option<Puzzle<'_>> {
    let fields: Vec<&str> = line.split(',').collect();
    let [id, fen, moves, rating, themes] = fields[..] else { return None };
    let (moves, rating) = (moves.split(' ').collect(), rating.parse().ok()?);
    Some(Puzzle { id, fen, moves, rating, themes })
}

fn solve(searcher: &mut Searcher, puzzle: &Puzzle, limits: &Limits) -> Result<(), Miss> {
    searcher.new_game();
    let mut board: Board = puzzle.fen.parse().expect("invalid position");
    let mut earlier = Vec::new();
    for (i, text) in puzzle.moves.iter().enumerate() {
        let expected = parse_uci_move(&board, text).expect("invalid move");
        // The opponent moves first, so the solver has every second move.
        if i % 2 == 1 {
            let (mv, _) = searcher.search(&board, &earlier, limits).expect("no legal moves");
            if mv != expected {
                let mut next = board.clone();
                next.play(mv);
                if next.status() == GameStatus::Won {
                    return Ok(());
                }
                let played = display_uci_move(&board, mv).to_string();
                return Err(Miss { played, expected: text.to_string() });
            }
        }
        earlier.push(board.hash_without_ep());
        board.play(expected);
    }
    Ok(())
}

fn print_table(title: &str, rows: &[(String, (u32, u32))]) {
    println!("\n{title}");
    for (name, (solved, total)) in rows {
        let percent = 100.0 * *solved as f64 / *total as f64;
        println!("  {name:<20} {solved:>4} / {total:<4} {percent:>5.1}%");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ms: u64 = args.first().map_or(1000, |s| s.parse().expect("invalid time"));
    let threads: usize = args.get(1).map_or(1, |s| s.parse().expect("invalid thread count"));
    let file = args.get(2).map_or("puzzles/lichess.csv", String::as_str);
    let text = std::fs::read_to_string(file).expect("cannot read the puzzle file");
    let puzzles: Vec<Puzzle> =
        text.lines().skip(1).map(|l| parse(l).expect("invalid puzzle")).collect();
    let limits = Limits { movetime: Some(Duration::from_millis(ms)), ..Default::default() };

    let next = AtomicUsize::new(0);
    let results = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            let work = || {
                let mut searcher = Searcher::new(64, Arc::default());
                while let Some(puzzle) = puzzles.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let result = solve(&mut searcher, puzzle, &limits);
                    results.lock().unwrap().push((puzzle, result));
                }
            };
            std::thread::Builder::new().stack_size(32 << 20).spawn_scoped(scope, work).unwrap();
        }
    });

    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|(p, _)| (p.rating, p.id));
    let mut levels: BTreeMap<u32, (u32, u32)> = BTreeMap::new();
    let mut themes: BTreeMap<&str, (u32, u32)> = BTreeMap::new();
    let mut solved = 0;
    println!("Missed puzzles (https://lichess.org/training/<id>):");
    for (puzzle, result) in &results {
        let ok = result.is_ok() as u32;
        solved += ok;
        let level = levels.entry(puzzle.rating / 200 * 200).or_default();
        *level = (level.0 + ok, level.1 + 1);
        for theme in puzzle.themes.split(' ') {
            let theme = themes.entry(theme).or_default();
            *theme = (theme.0 + ok, theme.1 + 1);
        }
        if let Err(miss) = result {
            println!(
                "  {} rating {}: played {}, solution {}",
                puzzle.id, puzzle.rating, miss.played, miss.expected
            );
        }
    }

    let rows: Vec<_> = levels.iter().map(|(r, &n)| (format!("{r}-{}", r + 199), n)).collect();
    print_table("By rating", &rows);
    // Small groups say little, so leave them out. Weakest themes first.
    let mut rows: Vec<_> =
        themes.iter().filter(|(_, n)| n.1 >= 20).map(|(t, &n)| (t.to_string(), n)).collect();
    rows.sort_by(|a, b| (a.1.0 * b.1.1).cmp(&(b.1.0 * a.1.1)));
    print_table("By theme (20+ puzzles)", &rows);
    let total = results.len();
    println!(
        "\nSolved {solved} of {total} ({:.1}%) at {ms} ms per move",
        100.0 * solved as f64 / total as f64
    );
}
