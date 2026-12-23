//! Makes training data for a neural network: Stormefish plays fast games against
//! itself and saves the quiet positions, with their score and the result.
//!
//!   cargo run --release --example selfplay -- play <file> <positions> [threads] [seed] [nodes]
//!   cargo run --release --example selfplay -- check <file>
//!   cargo run --release --example selfplay -- text <file>
//!
//! `play` writes a new file and never replaces one. Use another seed for more
//! games: game number n of a seed is always the same. If it is interrupted, the
//! games already written can still be used. `check` looks for errors and prints
//! statistics. `text` prints `<FEN> | <score> | <result>` for each position, which
//! the trainer bullet reads; score and result are White's. `Record` is the format.

use std::collections::HashSet;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Instant;

use stormefish::bitboard::BitBoard;
use stormefish::eval::insufficient_material;
use stormefish::movegen::Status;
use stormefish::position::Position;
use stormefish::search::{MATE, Searcher};
use stormefish::time::Limits;
use stormefish::types::{Color, Move, Square};

const USAGE: &str = "usage: selfplay play <file> <positions> [threads] [seed] [nodes]
       selfplay check <file>
       selfplay text <file>";
const DEFAULT_NODES: u64 = 5_000;
const HASH_MB: usize = 4;

const OPENINGS: &str = include_str!("../openings/lichess.txt");
/// A game starts with part of a realistic opening, at least this many plies...
const MIN_OPENING: u64 = 2;
/// ...followed by random moves, so that games differ and mistakes occur.
const RANDOM_PLIES: usize = 4;
/// Openings with a larger advantage are skipped.
const MAX_OPENING_SCORE: i32 = 300;

/// A side is given the win after this many plies in a row with this score.
const WIN_SCORE: i32 = 1_000;
const WIN_PLIES: u32 = 6;
/// A draw is agreed after this many level plies in a row, late in the game.
const DRAW_SCORE: i32 = 8;
const DRAW_PLIES: u32 = 12;
const DRAW_FROM: usize = 80;
const MAX_PLIES: usize = 400;

/// One position in 32 bytes, numbers with the lowest byte first:
///
/// | Bytes | Contents |
/// | --- | --- |
/// | 0-7 | occupied squares, a1 is the lowest bit |
/// | 8-23 | pieces on them in that order, 4 bits each, lowest first: 0 pawn to 5 king, plus 8 for Black |
/// | 24-25 | score in centipawns for White |
/// | 26 | result for White: 0 loss, 1 draw, 2 win |
/// | 27 | side to move: 0 White, 1 Black |
/// | 28 | halfmove clock |
/// | 29 | en passant square, 64 if none |
/// | 30-31 | plies since the start of the game |
///
/// Castling rights are left out: the network does not see them.
type Record = [u8; 32];

fn pack(board: &Position, white_score: i32, ply: usize) -> Record {
    let mut record = [0; 32];
    let occupied = board.occupied();
    record[..8].copy_from_slice(&occupied.0.to_le_bytes());
    for (i, sq) in squares(occupied).enumerate() {
        let black = board.color_on(sq) == Some(Color::Black);
        let code = board.piece_on(sq).unwrap() as u8 | (black as u8) << 3;
        record[8 + i / 2] |= code << (4 * (i % 2));
    }
    record[24..26].copy_from_slice(&(white_score as i16).to_le_bytes());
    record[27] = (board.side_to_move() == Color::Black) as u8;
    record[28] = board.halfmove_clock().min(255) as u8;
    record[29] = board.en_passant().map_or(64, |sq| sq.index() as u8);
    record[30..].copy_from_slice(&(ply as u16).to_le_bytes());
    record
}

fn squares(set: BitBoard) -> impl Iterator<Item = Square> {
    (0..64).map(Square::from_index).filter(move |&sq| set.has(sq))
}

fn score(record: &Record) -> i32 {
    i16::from_le_bytes([record[24], record[25]]) as i32
}

fn ply(record: &Record) -> u16 {
    u16::from_le_bytes([record[30], record[31]])
}

fn fen(record: &Record) -> String {
    let occupied = BitBoard(u64::from_le_bytes(record[..8].try_into().unwrap()));
    let mut cells = [None; 64];
    for (i, sq) in squares(occupied).take(32).enumerate() {
        let code = record[8 + i / 2] >> (4 * (i % 2)) & 15;
        let letter = b"pnbrqk??"[code as usize & 7] as char;
        cells[sq.index()] = Some(if code & 8 == 0 { letter.to_ascii_uppercase() } else { letter });
    }
    let mut out = String::new();
    for rank in (0..8).rev() {
        let mut empty = 0;
        for file in 0..8 {
            match cells[Square::new(file, rank).index()] {
                None => empty += 1,
                Some(letter) => {
                    if empty > 0 {
                        out += &empty.to_string();
                        empty = 0;
                    }
                    out.push(letter);
                }
            }
        }
        if empty > 0 {
            out += &empty.to_string();
        }
        if rank > 0 {
            out.push('/');
        }
    }
    let side = if record[27] == 0 { 'w' } else { 'b' };
    let en_passant = match record[29] {
        sq @ 0..64 => format!("{}{}", (b'a' + sq % 8) as char, sq / 8 + 1),
        _ => "-".into(),
    };
    format!("{out} {side} - {en_passant} {} {}", record[28], ply(record) / 2 + 1)
}

/// SplitMix64, a small random number generator.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// The position after a random opening, and the hashes of those before it.
fn opening(openings: &[Vec<&str>], random: &mut Random) -> Option<(Position, Vec<u64>)> {
    let line = &openings[random.below(openings.len() as u64) as usize];
    let known = MIN_OPENING + random.below(line.len() as u64 - MIN_OPENING + 1);
    let mut board = Position::default();
    let mut path = Vec::new();
    for ply in 0..known as usize + RANDOM_PLIES {
        let mv = if ply < known as usize {
            board.parse_move(line[ply]).expect("illegal move in the openings")
        } else {
            let moves = board.legal_moves();
            if moves.is_empty() {
                return None;
            }
            moves[random.below(moves.len() as u64) as usize]
        };
        path.push(board.hash());
        board.play(mv);
    }
    Some((board, path))
}

/// Plays one game and returns its quiet positions. Empty if the opening was
/// too one-sided.
fn play_game(searcher: &mut Searcher, openings: &[Vec<&str>], seed: u64, game: u64, nodes: u64) -> Vec<Record> {
    // Mixing the seed first keeps the games of nearby seeds apart.
    let mut random = Random(Random(seed).next() ^ game.wrapping_mul(0xd134_2543_de82_ef95));
    let Some((mut board, mut path)) = opening(openings, &mut random) else { return Vec::new() };
    searcher.new_game();
    let limits = Limits { nodes: Some(nodes), ..Limits::default() };
    let mut records = Vec::new();
    let (mut winning, mut level) = (0i32, 0);
    let mut first = true;
    let result = loop {
        match board.status() {
            // The side to move is mated.
            Status::Won => break if board.side_to_move() == Color::White { 0 } else { 2 },
            Status::Drawn => break 1,
            Status::Ongoing => {}
        }
        let key = board.hash();
        let seen = path.iter().rev().take(board.halfmove_clock() as usize).filter(|&&k| k == key).count();
        if seen >= 2 || insufficient_material(&board) || path.len() >= MAX_PLIES {
            break 1;
        }
        let Some((mv, score)) = searcher.search(&board, &path, &limits) else { break 1 };
        if first && score.abs() > MAX_OPENING_SCORE {
            return Vec::new();
        }
        first = false;
        let white = if board.side_to_move() == Color::White { score } else { -score };
        if is_quiet(&board, mv) && score.abs() < MATE - 1_000 {
            records.push(pack(&board, white, path.len()));
        }
        // `winning` counts plies in a row, positive for White.
        winning = if white >= WIN_SCORE {
            winning.max(0) + 1
        } else if white <= -WIN_SCORE {
            winning.min(0) - 1
        } else {
            0
        };
        if winning.unsigned_abs() >= WIN_PLIES {
            break if winning > 0 { 2 } else { 0 };
        }
        level = if path.len() >= DRAW_FROM && white.abs() <= DRAW_SCORE { level + 1 } else { 0 };
        if level >= DRAW_PLIES {
            break 1;
        }
        path.push(key);
        board.play(mv);
    };
    for record in &mut records {
        record[26] = result;
    }
    records
}

/// Whether the score can be judged without calculating captures.
fn is_quiet(board: &Position, best: Move) -> bool {
    board.checkers().is_empty() && !board.is_capture(best) && best.promotion.is_none()
}

fn openings() -> Vec<Vec<&'static str>> {
    OPENINGS
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| line.split_whitespace().collect())
        .collect()
}

fn play(file: &str, wanted: u64, threads: usize, seed: u64, nodes: u64) -> io::Result<()> {
    let mut out = BufWriter::new(File::create_new(file)?);
    let openings = openings();
    let next_game = AtomicU64::new(0);
    let done = AtomicBool::new(false);
    let start = Instant::now();
    println!("{wanted} positions, {threads} threads, seed {seed}, {nodes} nodes per move");
    thread::scope(|scope| {
        let (sender, games) = mpsc::sync_channel::<Vec<Record>>(1_000);
        for _ in 0..threads {
            let sender = sender.clone();
            let (openings, next_game, done) = (&openings, &next_game, &done);
            thread::Builder::new()
                .stack_size(32 << 20)
                .spawn_scoped(scope, move || {
                    let mut searcher = Searcher::new(HASH_MB, Arc::default());
                    while !done.load(Ordering::Relaxed) {
                        let game = next_game.fetch_add(1, Ordering::Relaxed);
                        let records = play_game(&mut searcher, openings, seed, game, nodes);
                        if !records.is_empty() && sender.send(records).is_err() {
                            break;
                        }
                    }
                })
                .expect("failed to start a thread");
        }
        drop(sender);
        let (mut positions, mut played) = (0, 0u64);
        let mut reported = Instant::now();
        // Dropping `games` at the end lets waiting threads stop.
        for records in games {
            for record in &records {
                out.write_all(record)?;
            }
            positions += records.len() as u64;
            played += 1;
            let finished = positions >= wanted;
            if finished || reported.elapsed().as_secs() >= 10 {
                out.flush()?;
                reported = Instant::now();
                let per_hour = positions as f64 / start.elapsed().as_secs_f64() * 3600.0;
                println!("{positions} positions, {played} games, {:.2} million an hour", per_hour / 1e6);
            }
            if finished {
                break;
            }
        }
        done.store(true, Ordering::Relaxed);
        Ok(())
    })
}

/// Calls `visit` for every record in the file.
fn read(file: &str, mut visit: impl FnMut(&Record) -> io::Result<()>) -> io::Result<()> {
    let mut input = BufReader::with_capacity(1 << 20, File::open(file)?);
    let mut record = [0; 32];
    loop {
        match input.read_exact(&mut record) {
            Ok(()) => visit(&record)?,
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            Err(e) => return Err(e),
        }
    }
}

/// What is wrong with a record, if anything.
fn problem(record: &Record) -> Option<&'static str> {
    let Ok(board) = fen(record).parse::<Position>() else { return Some("not a legal position") };
    if !board.checkers().is_empty() {
        return Some("in check");
    }
    if record[26] > 2 || record[27] > 1 || score(record).abs() >= MATE - 1_000 {
        return Some("bad result, side or score");
    }
    None
}

fn check(file: &str) -> io::Result<()> {
    let (mut total, mut bad, mut black) = (0u64, 0u64, 0u64);
    let mut results = [0u64; 3];
    let mut pieces = [0u64; 4];
    // By White's score: positions and points.
    let mut bands = [(0u64, 0.0f64); 9];
    let mut seen = HashSet::new();
    read(file, |record| {
        total += 1;
        if let Some(what) = problem(record) {
            bad += 1;
            if bad <= 5 {
                println!("{what}: {}", fen(record));
            }
            return Ok(());
        }
        results[record[26] as usize] += 1;
        black += record[27] as u64;
        let count = u64::from_le_bytes(record[..8].try_into().unwrap()).count_ones();
        pieces[(count as usize - 1) / 8] += 1;
        let band = &mut bands[(score(record).clamp(-899, 899) + 900) as usize / 200];
        band.0 += 1;
        band.1 += record[26] as f64 / 2.0;
        // Pieces and side to move; enough to recognise a repeated position.
        let mut same = [0u8; 25];
        same[..24].copy_from_slice(&record[..24]);
        same[24] = record[27];
        seen.insert(same);
        Ok(())
    })?;
    let percent = |n: u64| 100.0 * n as f64 / total.max(1) as f64;
    println!("Positions: {total}, with errors: {bad}");
    println!("Different positions: {:.1}%", percent(seen.len() as u64));
    println!("Black to move: {:.1}%", percent(black));
    println!(
        "White wins {:.1}%, draws {:.1}%, Black wins {:.1}%",
        percent(results[2]), percent(results[1]), percent(results[0])
    );
    println!("Pieces on the board: 2-8 {:.1}%, 9-16 {:.1}%, 17-24 {:.1}%, 25-32 {:.1}%",
        percent(pieces[0]), percent(pieces[1]), percent(pieces[2]), percent(pieces[3]));
    println!("White's score (centipawns), positions, points White got:");
    for (i, (count, points)) in bands.iter().enumerate() {
        let from = i as i32 * 200 - 900;
        println!("  {:>5} to {:>5}: {:5.1}%  {:5.1}%", from, from + 199,
            percent(*count), 100.0 * points / (*count).max(1) as f64);
    }
    if bad > 0 { Err(io::Error::other("the file has errors")) } else { Ok(()) }
}

fn text(file: &str) -> io::Result<()> {
    let mut out = BufWriter::new(io::stdout().lock());
    read(file, |record| {
        writeln!(out, "{} | {} | {:.1}", fen(record), score(record), record[26] as f64 / 2.0)
    })?;
    out.flush()
}

fn main() -> io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let number = |i: usize, default: u64| {
        args.get(i).map_or(default, |v| v.replace('_', "").parse().expect(USAGE))
    };
    match args.as_slice() {
        ["play", file, _, ..] if args.len() <= 6 => {
            let cores = thread::available_parallelism().map_or(1, |n| n.get() as u64);
            play(file, number(2, 0), number(3, cores).max(1) as usize, number(4, 1), number(5, DEFAULT_NODES))
        }
        ["check", file] => check(file),
        ["text", file] => text(file),
        _ => Err(io::Error::other(USAGE)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_keeps_the_position() {
        for text in [
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1",
            "r4rk1/pb3ppp/8/1p1Pp1B1/8/qBnP2Q1/P1R2PPP/5K1R b - - 5 19",
            "8/8/8/2k5/3Pp3/8/8/4K3 b - d3 0 1",
            "8/8/8/8/6p1/4P1k1/8/5K2 w - - 99 68",
        ] {
            let board: Position = text.parse().unwrap();
            let move_number: usize = text.rsplit(' ').next().unwrap().parse().unwrap();
            let record = pack(&board, -321, (move_number - 1) * 2);
            assert_eq!(fen(&record), text);
            assert_eq!(score(&record), -321);
            assert_eq!(problem(&record).is_none(), board.checkers().is_empty());
        }
    }

    #[test]
    fn a_game_can_be_repeated() {
        thread::Builder::new().stack_size(32 << 20).spawn(|| {
            let openings = openings();
            let mut searcher = Searcher::new(1, Arc::default());
            let mut games = |seed| -> Vec<Vec<Record>> {
                (0..8).map(|game| play_game(&mut searcher, &openings, seed, game, 200)).collect()
            };
            let first = games(1);
            assert!(first.iter().flatten().count() > 100);
            assert!(first.iter().flatten().all(|record| problem(record).is_none()));
            assert_eq!(first, games(1));
            assert_ne!(first, games(2));
        }).unwrap().join().unwrap();
    }
}
