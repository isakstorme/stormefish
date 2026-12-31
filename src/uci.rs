//! UCI protocol: reads commands from standard input, keeps the position, and
//! answers `go` from a book of searched positions or with a search on a separate thread.
//!
//! Pondering is searching in the opponent's time: `go ponder` comes with the position after
//! the reply that the engine expects. Then `ponderhit` tells that it was played, and `stop`
//! that another move was. The search has no time limit before that, and is not answered.

use std::io::{self, BufRead};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[cfg(feature = "tune")]
use crate::params;
use crate::position::Position;
use crate::search::Searcher;
use crate::searched_book::SearchedBook;
use crate::time::Limits;
use crate::types::{Color, Move};

const DEFAULT_HASH_MB: usize = 64;
const DEFAULT_OVERHEAD_MS: u64 = 50;
const MAX_THREADS: usize = 64;
/// No position has more moves than this.
const MAX_LINES: usize = 218;

struct Engine {
    searcher: Arc<Mutex<Searcher>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    /// While the worker ponders: where to write when `ponderhit` came. Every search gets a
    /// new one, so it does not matter whether the search has started or finished by then.
    ponderhit: Option<Arc<OnceLock<Instant>>>,
    /// The option `Ponder`: name the expected reply after `bestmove`.
    ponder: bool,
    /// From the option `BookFile`, and not there by default.
    searched_book: Option<SearchedBook>,
    /// Whether "out of book" has been printed this game. Shared with the worker, which
    /// only prints it for a move that is played.
    left_book: Arc<AtomicBool>,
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
        ponderhit: None,
        ponder: false,
        searched_book: None,
        left_book: Arc::default(),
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
                println!("option name Ponder type check default false");
                println!("option name MultiPV type spin default 1 min 1 max {MAX_LINES}");
                println!("option name BookFile type string default <empty>");
                println!(
                    "option name Move Overhead type spin default {DEFAULT_OVERHEAD_MS} min 0 max 5000"
                );
                #[cfg(feature = "tune")]
                for (name, value, min, max) in params::all() {
                    println!("option name {name} type spin default {value} min {min} max {max}");
                }
                println!("uciok");
            }
            Some(&"isready") => println!("readyok"),
            Some(&"ucinewgame") => {
                engine.halt();
                engine.searcher.lock().unwrap().new_game();
                engine.left_book.store(false, Ordering::Relaxed);
            }
            Some(&"setoption") => engine.set_option(&words),
            Some(&"position") => {
                engine.halt();
                if let Err(e) = engine.set_position(&words[1..]) {
                    println!("info string {e}");
                }
            }
            Some(&"go") => engine.go(&words[1..]),
            Some(&"ponderhit") => {
                if let Some(hit) = engine.ponderhit.take() {
                    let _ = hit.set(Instant::now());
                }
            }
            Some(&"stop") => engine.halt(),
            Some(&"quit") => {
                engine.halt();
                return;
            }
            _ => {}
        }
    }
    // Input closed: let a bounded search finish, so piping commands in works. Pondering
    // would never end, since no `ponderhit` can come.
    if engine.ponderhit.is_some() {
        engine.halt();
    }
    if let Some(worker) = engine.worker.take() {
        let _ = worker.join();
    }
}

impl Engine {
    fn halt(&mut self) {
        // Release, so that a worker that sees this also sees an earlier `ponderhit`.
        self.stop.store(true, Ordering::Release);
        self.ponderhit = None;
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
            "multipv" => {
                if let Ok(n) = value.parse::<usize>() {
                    self.halt();
                    self.searcher.lock().unwrap().lines = n.clamp(1, MAX_LINES);
                }
            }
            "ponder" => self.ponder = value.eq_ignore_ascii_case("true"),
            "bookfile" => self.load_book(&value),
            "move overhead" => {
                if let Ok(ms) = value.parse::<u64>() {
                    self.overhead = Duration::from_millis(ms.min(5000));
                }
            }
            #[cfg(feature = "tune")]
            _ if value.parse().is_ok_and(|value| params::set(&name, value)) => {}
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
        self.ponderhit = words.contains(&"ponder").then(Arc::default);
        let ponderhit = self.ponderhit.clone();
        let limits = Limits {
            depth: arg("depth").map(|d| d.clamp(1, 100) as i32),
            nodes: arg("nodes").map(|n| n.max(1) as u64),
            movetime: millis("movetime"),
            clock: millis(time).map(|t| (t, millis(inc).unwrap_or_default())),
            moves_to_go: arg("movestogo").map(|n| n.max(1) as u32),
            overhead: self.overhead,
            ponderhit: ponderhit.clone(),
        };
        let infinite = words.contains(&"infinite");

        // Leave out all moves but these, if there are any.
        let only = words.iter().skip_while(|&&w| w != "searchmoves").skip(1);
        let only = only.map_while(|w| w.parse().ok());
        let only: Vec<Move> = only.filter(|&mv| self.board.is_legal(mv)).collect();
        let mut excluded = self.board.legal_moves();
        excluded.retain(|mv| !only.is_empty() && !only.contains(mv));

        // Use the book when playing, not when analysing to a fixed depth or chosen moves.
        let playing = (limits.clock.is_some() || limits.movetime.is_some())
            && !infinite
            && only.is_empty();
        let book = self.searched_book.as_ref().filter(|_| playing);
        let booked = book.and_then(|book| book.pick(&self.board, &self.game));
        let has_book = book.is_some();

        self.stop.store(false, Ordering::Relaxed);
        let (searcher, stop) = (self.searcher.clone(), self.stop.clone());
        let (board, game) = (self.board.clone(), self.game.clone());
        let (left_book, name_reply) = (self.left_book.clone(), self.ponder);
        self.worker = Some(
            thread::Builder::new()
                .stack_size(32 << 20)
                .spawn(move || {
                    let (best, reply) = {
                        let mut searcher = searcher.lock().unwrap();
                        if let Some((mv, _)) = booked {
                            (Some(mv), searcher.table_reply(&board, mv))
                        } else {
                            searcher.excluded = excluded;
                            let best = searcher.search(&board, &game, &limits);
                            searcher.excluded.clear();
                            (best.map(|(mv, _)| mv), searcher.reply())
                        }
                    };
                    // UCI forbids answering an infinite search before `stop`, and pondering
                    // before `stop` or `ponderhit`, also when there is nothing left to do.
                    let expected = || ponderhit.as_ref().is_none_or(|hit| hit.get().is_some());
                    while !stop.load(Ordering::Acquire) && (infinite || !expected()) {
                        thread::sleep(Duration::from_millis(1));
                    }
                    let Some(mv) = best else {
                        println!("bestmove 0000");
                        return;
                    };
                    if let Some((_, score)) = booked {
                        println!("info string book move, score {score}");
                    } else if has_book && expected() && !left_book.swap(true, Ordering::Relaxed) {
                        // The first move after leaving the book, once per game. After a wrong
                        // guess the move is not played, and the game may still be in the book.
                        println!("info string out of book, played {mv}");
                    }
                    match reply.filter(|_| name_reply) {
                        Some(reply) => println!("bestmove {mv} ponder {reply}"),
                        None => println!("bestmove {mv}"),
                    }
                })
                .expect("failed to start search thread"),
        );
    }
}
