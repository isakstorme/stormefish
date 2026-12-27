//! UCI protocol: reads commands from standard input, keeps the position, and
//! answers `go` from the opening book or with a search on a separate thread.

use std::io::{self, BufRead};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::book::Book;
use crate::position::Position;
use crate::search::Searcher;
use crate::searched_book::SearchedBook;
use crate::time::Limits;
use crate::types::Color;

const DEFAULT_HASH_MB: usize = 64;
const DEFAULT_OVERHEAD_MS: u64 = 50;
const MAX_THREADS: usize = 64;

struct Engine {
    searcher: Arc<Mutex<Searcher>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    book: Book,
    own_book: bool,
    /// From the option `BookFile`, and not there by default.
    searched_book: Option<SearchedBook>,
    /// Whether "out of book" has been printed this game.
    left_book: bool,
    overhead: Duration,
    board: Position,
    game: Vec<u64>,
}

/// Reads UCI commands from standard input until `quit` or the end of input.
pub fn run() {
    let stop = Arc::new(AtomicBool::new(false));
    let mut searcher = Searcher::new(DEFAULT_HASH_MB, stop.clone());
    searcher.verbose = true;
    let mut engine = Engine {
        searcher: Arc::new(Mutex::new(searcher)),
        stop,
        worker: None,
        book: Book::embedded(),
        own_book: true,
        searched_book: None,
        left_book: false,
        overhead: Duration::from_millis(DEFAULT_OVERHEAD_MS),
        board: Position::default(),
        game: Vec::new(),
    };
    for line in io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.first() {
            Some(&"uci") => {
                let network = if cfg!(feature = "own-games") { " own games" } else { "" };
                println!("id name Stormefish {}{network}", env!("CARGO_PKG_VERSION"));
                println!("id author isakstorme");
                println!("option name Hash type spin default {DEFAULT_HASH_MB} min 1 max 4096");
                println!("option name Threads type spin default 1 min 1 max {MAX_THREADS}");
                println!("option name OwnBook type check default true");
                println!("option name BookFile type string default <empty>");
                println!(
                    "option name Move Overhead type spin default {DEFAULT_OVERHEAD_MS} min 0 max 5000"
                );
                println!("uciok");
            }
            Some(&"isready") => println!("readyok"),
            Some(&"ucinewgame") => {
                engine.halt();
                engine.searcher.lock().unwrap().new_game();
                engine.left_book = false;
            }
            Some(&"setoption") => engine.set_option(&words),
            Some(&"position") => {
                engine.halt();
                if let Err(e) = engine.set_position(&words[1..]) {
                    println!("info string {e}");
                }
            }
            Some(&"go") => engine.go(&words[1..]),
            Some(&"stop") => engine.halt(),
            Some(&"quit") => {
                engine.halt();
                return;
            }
            _ => {}
        }
    }
    // Input closed: let a bounded search finish, so piping commands in works.
    if let Some(worker) = engine.worker.take() {
        let _ = worker.join();
    }
}

impl Engine {
    fn halt(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }

    fn set_option(&mut self, words: &[&str]) {
        let Some(split) = words.iter().position(|&w| w == "value") else { return };
        let name = words[2.min(split)..split].join(" ").to_lowercase();
        let value = words[split + 1..].join(" ");
        match name.as_str() {
            "hash" => {
                if let Ok(mb) = value.parse::<usize>() {
                    self.halt();
                    self.searcher.lock().unwrap().resize(mb.clamp(1, 4096));
                }
            }
            "threads" => {
                if let Ok(n) = value.parse::<usize>() {
                    self.halt();
                    self.searcher.lock().unwrap().set_threads(n.clamp(1, MAX_THREADS));
                }
            }
            "ownbook" => self.own_book = value.eq_ignore_ascii_case("true"),
            "bookfile" => self.load_book(&value),
            "move overhead" => {
                if let Ok(ms) = value.parse::<u64>() {
                    self.overhead = Duration::from_millis(ms.min(5000));
                }
            }
            _ => println!("info string unknown option {name}"),
        }
    }

    /// Loads the book of searched positions. Without a usable file, the engine plays on
    /// without it.
    fn load_book(&mut self, path: &str) {
        self.searched_book = None;
        if matches!(path, "" | "<empty>") {
            return;
        }
        match SearchedBook::load(path) {
            Ok(book) => {
                println!("info string BookFile {path}: {} positions", book.len());
                self.searched_book = Some(book);
            }
            Err(e) => println!("info string BookFile {path} is not used: {e}"),
        }
    }

    fn set_position(&mut self, words: &[&str]) -> Result<(), String> {
        let split = words.iter().position(|&w| w == "moves").unwrap_or(words.len());
        let mut board = match words.first() {
            Some(&"startpos") => Position::default(),
            Some(&"fen") => {
                let fen = words[1..split].join(" ");
                fen.parse().map_err(|e| format!("invalid fen: {e}"))?
            }
            _ => return Err("expected startpos or fen".into()),
        };
        let mut game = Vec::new();
        for text in words.iter().skip(split + 1) {
            let mv = board.parse_move(text).ok_or_else(|| format!("illegal move {text}"))?;
            game.push(board.hash());
            board.play(mv);
        }
        self.board = board;
        self.game = game;
        Ok(())
    }

    fn go(&mut self, words: &[&str]) {
        self.halt();
        let arg = |name: &str| {
            let i = words.iter().position(|&w| w == name)?;
            words.get(i + 1)?.parse::<i64>().ok()
        };
        let millis = |name: &str| arg(name).map(|ms| Duration::from_millis(ms.max(0) as u64));
        let (time, inc) = match self.board.side_to_move() {
            Color::White => ("wtime", "winc"),
            Color::Black => ("btime", "binc"),
        };
        let limits = Limits {
            depth: arg("depth").map(|d| d.clamp(1, 100) as i32),
            nodes: arg("nodes").map(|n| n.max(1) as u64),
            movetime: millis("movetime"),
            clock: millis(time).map(|t| (t, millis(inc).unwrap_or_default())),
            moves_to_go: arg("movestogo").map(|n| n.max(1) as u32),
            overhead: self.overhead,
        };
        let infinite = words.contains(&"infinite");

        // Use the books when playing, not when analysing to a fixed depth.
        let playing = (limits.clock.is_some() || limits.movetime.is_some()) && !infinite;
        if let Some(book) = self.searched_book.as_ref().filter(|_| playing) {
            if let Some((mv, score)) = book.pick(&self.board, &self.game) {
                println!("info string book move, score {score}");
                println!("bestmove {mv}");
                return;
            }
        }
        if self.own_book && playing {
            if let Some(mv) = self.book.pick(&self.board) {
                println!("info string book move");
                println!("bestmove {mv}");
                return;
            }
        }
        // Announce the first move after leaving the book, once per game.
        let announce = (self.own_book || self.searched_book.is_some()) && playing && !self.left_book;
        self.left_book |= announce;

        self.stop.store(false, Ordering::Relaxed);
        let (searcher, stop) = (self.searcher.clone(), self.stop.clone());
        let (board, game) = (self.board.clone(), self.game.clone());
        self.worker = Some(
            thread::Builder::new()
                .stack_size(32 << 20)
                .spawn(move || {
                    let best = searcher.lock().unwrap().search(&board, &game, &limits);
                    // UCI forbids answering an infinite search before `stop`.
                    while infinite && !stop.load(Ordering::Relaxed) {
                        thread::sleep(Duration::from_millis(5));
                    }
                    match best {
                        Some((mv, _)) => {
                            if announce {
                                println!("info string out of book, played {mv}");
                            }
                            println!("bestmove {mv}");
                        }
                        None => println!("bestmove 0000"),
                    }
                })
                .expect("failed to start search thread"),
        );
    }
}
