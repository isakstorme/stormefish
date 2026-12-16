//! Plays two UCI engines against each other and reports the score.
//!
//! cargo run --release --example match -- "<engine A>" "<engine B>" <games> <ms per move> [threads]
//!
//! An engine is a path optionally followed by `;Name=Value` options, e.g.
//! "stockfish;UCI_LimitStrength=true;UCI_Elo=1800". Each random opening is
//! played twice with colours swapped.

use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use cozy_chess::util::{display_uci_move, parse_uci_move};
use cozy_chess::{Board, Color, GameStatus};
use stormefish::eval::insufficient_material;
use stormefish::search::all_moves;

struct Uci {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Uci {
    fn start(spec: &str) -> Self {
        let mut parts = spec.split(';');
        let mut child = Command::new(parts.next().unwrap())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap_or_else(|e| panic!("cannot start {spec}: {e}"));
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let mut uci = Self { child, input, output };
        uci.send("uci");
        uci.wait_for("uciok");
        for (name, value) in parts.filter_map(|o| o.split_once('=')) {
            uci.send(&format!("setoption name {name} value {value}"));
        }
        uci
    }

    fn send(&mut self, line: &str) {
        writeln!(self.input, "{line}").expect("engine died");
    }

    fn wait_for(&mut self, prefix: &str) -> String {
        loop {
            let mut line = String::new();
            let n = self.output.read_line(&mut line).expect("engine died");
            assert!(n > 0, "engine closed its output");
            if line.starts_with(prefix) {
                return line;
            }
        }
    }
}

impl Drop for Uci {
    fn drop(&mut self) {
        let _ = writeln!(self.input, "quit");
        let _ = self.child.wait();
    }
}

fn random(n: usize) -> usize {
    RandomState::new().hash_one(0u8) as usize % n
}

/// Eight random plies, retried until the game is still going.
fn random_opening() -> Vec<String> {
    'retry: loop {
        let (mut board, mut moves) = (Board::default(), Vec::new());
        for _ in 0..8 {
            let legal = all_moves(&board);
            if legal.is_empty() {
                continue 'retry;
            }
            let mv = legal[random(legal.len())];
            moves.push(display_uci_move(&board, mv).to_string());
            board.play(mv);
        }
        // Skip openings that are already lopsided.
        if board.status() == GameStatus::Ongoing && stormefish::eval::evaluate(&board).abs() < 120 {
            return moves;
        }
    }
}

/// Returns the winner, or `None` for a draw.
fn play(white: &mut Uci, black: &mut Uci, opening: &[String], ms: u64) -> Option<Color> {
    let mut board = Board::default();
    let mut seen: HashMap<u64, u32> = HashMap::new();
    let mut moves = opening.to_vec();
    for mv in opening {
        *seen.entry(board.hash_without_ep()).or_default() += 1;
        board.play(parse_uci_move(&board, mv).unwrap());
    }
    for engine in [&mut *white, &mut *black] {
        engine.send("ucinewgame");
        engine.send("isready");
        engine.wait_for("readyok");
    }
    loop {
        match board.status() {
            GameStatus::Won => return Some(!board.side_to_move()),
            GameStatus::Drawn => return None,
            GameStatus::Ongoing => {}
        }
        let count = seen.entry(board.hash_without_ep()).or_default();
        *count += 1;
        if *count >= 3 || insufficient_material(&board) || moves.len() > 400 {
            return None;
        }
        let side = board.side_to_move();
        let engine = if side == Color::White { &mut *white } else { &mut *black };
        engine.send(&format!("position startpos moves {}", moves.join(" ")));
        engine.send(&format!("go movetime {ms}"));
        let reply = engine.wait_for("bestmove");
        let text = reply.split_whitespace().nth(1).unwrap_or("");
        match parse_uci_move(&board, text) {
            Ok(mv) if board.is_legal(mv) => board.play(mv),
            _ => {
                eprintln!("ILLEGAL MOVE {text:?} by {side:?} in {board}");
                return Some(!side);
            }
        }
        moves.push(text.to_owned());
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    assert!(args.len() >= 4, "usage: match <engine A> <engine B> <games> <ms per move> [threads]");
    let pairs = args[2].parse::<usize>().unwrap().div_ceil(2);
    let ms: u64 = args[3].parse().unwrap();
    let threads: usize = args.get(4).map_or(1, |t| t.parse().unwrap());
    let next = AtomicUsize::new(0);
    let tally = Mutex::new([0u32; 3]); // A wins, draws, A losses
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let (mut a, mut b) = (Uci::start(&args[0]), Uci::start(&args[1]));
                while next.fetch_add(1, Ordering::Relaxed) < pairs {
                    let opening = random_opening();
                    let first = play(&mut a, &mut b, &opening, ms);
                    let second = play(&mut b, &mut a, &opening, ms);
                    let mut t = tally.lock().unwrap();
                    for (result, a_is) in [(first, Color::White), (second, Color::Black)] {
                        t[result.map_or(1, |w| if w == a_is { 0 } else { 2 })] += 1;
                    }
                }
            });
        }
    });
    let [w, d, l] = tally.into_inner().unwrap();
    let n = (w + d + l) as f64;
    let score = (w as f64 + d as f64 / 2.0) / n;
    println!("A: +{w} ={d} -{l}  ({:.1}%)", score * 100.0);
    if score > 0.0 && score < 1.0 {
        let elo = |s: f64| -400.0 * (1.0 / s.clamp(0.001, 0.999) - 1.0).log10();
        let var = (w as f64 * (1.0 - score).powi(2)
            + d as f64 * (0.5 - score).powi(2)
            + l as f64 * score.powi(2))
            / n;
        let margin = 1.96 * (var / n).sqrt();
        println!(
            "Elo difference {:+.0} (95% interval {:+.0} to {:+.0})",
            elo(score),
            elo(score - margin),
            elo(score + margin)
        );
    }
}
