//! Plays two UCI engines against each other and reports the score.
//!
//! cargo run --release --example match -- "<engine A>" "<engine B>" <games> <ms per move> [threads] [--sprt <elo0> <elo1>]
//!
//! An engine is a path optionally followed by `;Name=Value` options, e.g.
//! "stockfish;UCI_LimitStrength=true;UCI_Elo=1800". Each random opening is
//! played twice with colours swapped. `Move Overhead` is set to 0 unless given,
//! so each engine really gets the time per move.
//!
//! With `--sprt <elo0> <elo1>`, the match is a sequential probability ratio
//! test of "A is elo0 stronger than B" against "A is elo1 stronger", with 5%
//! risk of either error. It stops as soon as one is accepted, or after <games>
//! games without a decision. `--sprt 0 5` asks whether A gains about 5 Elo.

use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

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
        let mut has_overhead = false;
        loop {
            let line = uci.wait_for("");
            has_overhead |= line.starts_with("option name Move Overhead ");
            if line.starts_with("uciok") {
                break;
            }
        }
        let options: Vec<(&str, &str)> = parts.filter_map(|o| o.split_once('=')).collect();
        // `go movetime` is the whole time per move here; an engine's lag
        // allowance would otherwise come out of it (50 ms of Stormefish's 100).
        if has_overhead && !options.iter().any(|(name, _)| name.eq_ignore_ascii_case("Move Overhead")) {
            uci.send("setoption name Move Overhead value 0");
        }
        for (name, value) in options {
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

/// Expected score for an Elo difference.
fn expected_score(elo: f64) -> f64 {
    1.0 / (1.0 + 10f64.powf(-elo / 400.0))
}

/// Log-likelihood ratio of H1 (`elo1`) over H0 (`elo0`) from game pairs:
/// `pairs[k]` counts pairs in which A scored k half-points out of 4. This is
/// the normalized GSPRT approximation fishtest uses, treating each pair as one
/// sample since both games share an opening.
fn llr(pairs: &[u32; 5], elo0: f64, elo1: f64) -> f64 {
    let n: f64 = pairs.iter().map(|&c| c as f64).sum();
    if n < 2.0 {
        return 0.0;
    }
    let score = |k: usize| k as f64 / 4.0;
    let mean = (0..5).map(|k| pairs[k] as f64 * score(k)).sum::<f64>() / n;
    let var = (0..5).map(|k| pairs[k] as f64 * (score(k) - mean).powi(2)).sum::<f64>() / n;
    if var <= 0.0 {
        return 0.0;
    }
    let (s0, s1) = (expected_score(elo0), expected_score(elo1));
    n * (s1 - s0) * (2.0 * mean - s0 - s1) / (2.0 * var)
}

/// LLR bounds for 5% false positives and 5% false negatives.
const SPRT_BOUNDS: (f64, f64) = (-2.944, 2.944); // ln(0.05 / 0.95), ln(0.95 / 0.05)

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: match <engine A> <engine B> <games> <ms per move> [threads] [--sprt <elo0> <elo1>]";
    let sprt = args.iter().position(|a| a == "--sprt").map(|i| {
        let hyp: Vec<f64> = args.drain(i..(i + 3).min(args.len())).skip(1).map(|v| v.parse().expect(usage)).collect();
        assert!(hyp.len() == 2 && hyp[0] < hyp[1], "{usage}; elo0 must be below elo1");
        (hyp[0], hyp[1])
    });
    assert!(args.len() >= 4, "{usage}");
    let pairs = args[2].parse::<usize>().unwrap().div_ceil(2);
    let ms: u64 = args[3].parse().unwrap();
    let threads: usize = args.get(4).map_or(1, |t| t.parse().unwrap());
    let next = AtomicUsize::new(0);
    let done = AtomicBool::new(false);
    // LLR and game count when a bound was first crossed. Pairs already being
    // played still finish and count in the score, but not in the decision.
    let decision: Mutex<Option<(f64, u32)>> = Mutex::new(None);
    let tally = Mutex::new(([0u32; 3], [0u32; 5])); // (A wins, draws, A losses), pairs by A's half-points
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let (mut a, mut b) = (Uci::start(&args[0]), Uci::start(&args[1]));
                while !done.load(Ordering::Relaxed) && next.fetch_add(1, Ordering::Relaxed) < pairs {
                    let opening = random_opening();
                    let first = play(&mut a, &mut b, &opening, ms);
                    let second = play(&mut b, &mut a, &opening, ms);
                    let mut guard = tally.lock().unwrap();
                    let (t, p) = &mut *guard;
                    let mut half_points = 0;
                    for (result, a_is) in [(first, Color::White), (second, Color::Black)] {
                        let i = result.map_or(1, |w| if w == a_is { 0 } else { 2 });
                        t[i] += 1;
                        half_points += 2 - i;
                    }
                    p[half_points] += 1;
                    if let Some((elo0, elo1)) = sprt {
                        let value = llr(p, elo0, elo1);
                        let games: u32 = t.iter().sum();
                        if games % 100 == 0 {
                            eprintln!("{games} games: +{} ={} -{}, LLR {value:.2}", t[0], t[1], t[2]);
                        }
                        if value <= SPRT_BOUNDS.0 || value >= SPRT_BOUNDS.1 {
                            decision.lock().unwrap().get_or_insert((value, games));
                            done.store(true, Ordering::Relaxed);
                        }
                    }
                }
            });
        }
    });
    let ([w, d, l], pair_counts) = tally.into_inner().unwrap();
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
    if let Some((elo0, elo1)) = sprt {
        let (lower, upper) = SPRT_BOUNDS;
        let bounds = format!("bounds {lower:.2}, {upper:.2}");
        match decision.into_inner().unwrap() {
            Some((value, games)) => {
                let verdict = if value >= upper {
                    format!("H1 accepted: A is stronger by about {elo1} Elo or more")
                } else {
                    format!("H0 accepted: A does not gain {elo1} Elo")
                };
                println!("SPRT [{elo0}, {elo1}]: {verdict} (LLR {value:.2} after {games} games, {bounds})");
            }
            None => {
                let value = llr(&pair_counts, elo0, elo1);
                println!("SPRT [{elo0}, {elo1}]: no decision yet, play more games (LLR {value:.2}, {bounds})");
            }
        }
    }
}
