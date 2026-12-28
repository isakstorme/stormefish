//! Plays two UCI engines against each other and reports the score.
//!
//! cargo run --release --example match -- "<engine A>" "<engine B>" <games> <time> [threads] [--openings <file>] [--sprt <elo0> <elo1>] [--save <file>]
//! cargo run --release --example match -- total <file>... [--sprt <elo0> <elo1>]
//!
//! An engine is a path optionally followed by `;Name=Value` options, e.g.
//! "stockfish;UCI_LimitStrength=true;UCI_Elo=1800". Each opening is played
//! twice with colours swapped: one from the file given with `--openings`, in random
//! order, or else eight random plies. See `openings.rs` for the file.
//!
//! <time> is either a clock, "5+0.05" for 5 seconds each plus 0.05 seconds per
//! move, or a whole number of milliseconds for every move. An engine that runs out
//! of time loses, and these losses are counted separately. Unless given,
//! `Move Overhead` (time kept back for lag) is set to 10 ms with a clock, and to 0
//! with a fixed time, so each engine really gets that time.
//!
//! An engine with the option `;Ponder=true` thinks in the opponent's time too, and the
//! result says how often it guessed the opponent's move. Both engines can then think at
//! once, so each game needs two processor cores.
//!
//! With `--sprt <elo0> <elo1>`, the match is a sequential probability ratio
//! test of "A is elo0 stronger than B" against "A is elo1 stronger", with 5%
//! risk of either error. It stops as soon as one is accepted, or after <games>
//! games without a decision. `--sprt 0 5` asks whether A gains about 5 Elo.
//!
//! `--save` writes the result to a file, and `total` adds up such files, so that one
//! match can be split over several computers (see `scripts/cloud_test.sh`).

use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use stormefish::eval::insufficient_material;
use stormefish::movegen::Status;
use stormefish::position::Position;
use stormefish::types::Color;

/// How long the engines may think.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pace {
    /// The same time for every move.
    Fixed(Duration),
    /// A clock for each side: the starting time and the increment per move.
    Clock(Duration, Duration),
}

impl Pace {
    /// "50" is milliseconds per move, "5+0.05" is a clock in seconds.
    fn parse(text: &str) -> Option<Pace> {
        let seconds = |text: &str| Duration::try_from_secs_f64(text.parse().ok()?).ok();
        let pace = match text.split_once('+') {
            Some((base, increment)) => Pace::Clock(seconds(base)?, seconds(increment)?),
            None => Pace::Fixed(Duration::from_millis(text.parse().ok()?)),
        };
        let (Pace::Fixed(time) | Pace::Clock(time, _)) = pace;
        (!time.is_zero()).then_some(pace)
    }
}

struct Uci {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    /// From the option `Ponder=true`.
    ponders: bool,
    /// While it ponders: the moves of the game, ending with the reply it expects.
    pondering: Option<Vec<String>>,
    /// How many times it pondered and the opponent then moved, and how many of these
    /// guesses were right.
    guesses: [u32; 2],
}

impl Uci {
    fn start(spec: &str, pace: Pace) -> Self {
        let mut parts = spec.split(';');
        let mut child = Command::new(parts.next().unwrap())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap_or_else(|e| panic!("cannot start {spec}: {e}"));
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let mut uci = Self { child, input, output, ponders: false, pondering: None, guesses: [0; 2] };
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
        // The engines run on this computer, so there is little lag. With a fixed
        // time even a little too much is harmless.
        let overhead = if matches!(pace, Pace::Clock(..)) { 10 } else { 0 };
        if has_overhead && !options.iter().any(|(name, _)| name.eq_ignore_ascii_case("Move Overhead")) {
            uci.send(&format!("setoption name Move Overhead value {overhead}"));
        }
        for (name, value) in options {
            uci.ponders |= name.eq_ignore_ascii_case("Ponder") && value.eq_ignore_ascii_case("true");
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

    /// Ends pondering when the guess was wrong or the game is over.
    fn stop_pondering(&mut self) {
        if self.pondering.take().is_some() {
            self.send("stop");
            self.wait_for("bestmove");
        }
    }

    /// The answer to `go` after these moves. If it pondered on them, it only has to finish.
    fn answer(&mut self, moves: &[String], go: &str) -> String {
        if let Some(expected) = &self.pondering {
            let right = expected == moves;
            self.guesses[0] += 1;
            self.guesses[1] += right as u32;
            if right {
                self.pondering = None;
                self.send("ponderhit");
                return self.wait_for("bestmove");
            }
            self.stop_pondering();
        }
        self.send(&format!("position startpos moves {}", moves.join(" ")));
        self.send(&format!("go {go}"));
        self.wait_for("bestmove")
    }

    /// Starts pondering on the reply in a `bestmove` line, if it names one. `moves` ends with
    /// the move in that line, which led to `board`.
    fn ponder(&mut self, board: &Position, moves: &[String], line: &str, go: &str) {
        let Some(reply) = expected_reply(line) else { return };
        if board.parse_move(reply).is_none() {
            eprintln!("ILLEGAL PONDER MOVE {reply:?} in {board}");
            return;
        }
        let mut moves = moves.to_vec();
        moves.push(reply.to_owned());
        self.send(&format!("position startpos moves {}", moves.join(" ")));
        self.send(&format!("go ponder {go}"));
        self.pondering = Some(moves);
    }
}

/// The reply in `bestmove <move> ponder <reply>`.
fn expected_reply(line: &str) -> Option<&str> {
    let mut words = line.split_whitespace().skip(2);
    (words.next() == Some("ponder")).then(|| words.next())?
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

/// Reads openings, one line of UCI moves each, and shuffles them.
fn read_openings(text: &str) -> Result<Vec<Vec<String>>, String> {
    let mut openings = Vec::new();
    for line in text.lines().filter(|line| !line.starts_with('#')) {
        let mut board = Position::default();
        let mut moves = Vec::new();
        for text in line.split_whitespace() {
            let mv = board.parse_move(text).ok_or_else(|| format!("illegal move {text} in {line:?}"))?;
            board.play(mv);
            moves.push(text.to_owned());
        }
        if moves.is_empty() || board.status() != Status::Ongoing {
            return Err(format!("unusable opening {line:?}"));
        }
        openings.push(moves);
    }
    if openings.is_empty() {
        return Err("no openings in the file".into());
    }
    for i in (1..openings.len()).rev() {
        openings.swap(i, random(i + 1));
    }
    Ok(openings)
}

/// Eight random plies, retried until the game is still going.
fn random_opening() -> Vec<String> {
    'retry: loop {
        let (mut board, mut moves) = (Position::default(), Vec::new());
        for _ in 0..8 {
            let legal = board.legal_moves();
            if legal.is_empty() {
                continue 'retry;
            }
            let mv = legal[random(legal.len())];
            moves.push(mv.to_string());
            board.play(mv);
        }
        // Skip openings that are already lopsided.
        if board.status() == Status::Ongoing && stormefish::eval::evaluate(&board).abs() < 120 {
            return moves;
        }
    }
}

/// How a game ended.
#[derive(Clone, Copy)]
struct Outcome {
    /// `None` for a draw.
    winner: Option<Color>,
    /// The loser ran out of time.
    on_time: bool,
}

fn play(white: &mut Uci, black: &mut Uci, opening: &[String], pace: Pace) -> Outcome {
    let ended = |winner| Outcome { winner, on_time: false };
    // Time left for White and Black.
    let mut clocks = [match pace {
        Pace::Clock(base, _) => base,
        Pace::Fixed(_) => Duration::MAX,
    }; 2];
    let mut board = Position::default();
    let mut seen: HashMap<u64, u32> = HashMap::new();
    let mut moves = opening.to_vec();
    for mv in opening {
        *seen.entry(board.hash()).or_default() += 1;
        board.play(board.parse_move(mv).unwrap());
    }
    for engine in [&mut *white, &mut *black] {
        // It may still ponder on the last game.
        engine.stop_pondering();
        engine.send("ucinewgame");
        engine.send("isready");
        engine.wait_for("readyok");
    }
    loop {
        match board.status() {
            Status::Won => return ended(Some(!board.side_to_move())),
            Status::Drawn => return ended(None),
            Status::Ongoing => {}
        }
        let count = seen.entry(board.hash()).or_default();
        *count += 1;
        if *count >= 3 || insufficient_material(&board) || moves.len() > 400 {
            return ended(None);
        }
        let side = board.side_to_move();
        let engine = if side == Color::White { &mut *white } else { &mut *black };
        let limits = |clocks: [Duration; 2]| match pace {
            Pace::Fixed(time) => format!("movetime {}", time.as_millis()),
            Pace::Clock(_, increment) => {
                let [white, black] = clocks.map(|time| time.as_millis());
                let increment = increment.as_millis();
                format!("wtime {white} btime {black} winc {increment} binc {increment}")
            }
        };
        let go = limits(clocks);
        let start = Instant::now();
        let reply = engine.answer(&moves, &go);
        if let Pace::Clock(_, increment) = pace {
            let clock = &mut clocks[side as usize];
            let Some(left) = clock.checked_sub(start.elapsed()) else {
                return Outcome { winner: Some(!side), on_time: true };
            };
            *clock = left + increment;
        }
        let text = reply.split_whitespace().nth(1).unwrap_or("");
        match board.parse_move(text) {
            Some(mv) => board.play(mv),
            None => {
                eprintln!("ILLEGAL MOVE {text:?} by {side:?} in {board}");
                return ended(Some(!side));
            }
        }
        moves.push(text.to_owned());
        if engine.ponders && board.status() == Status::Ongoing {
            engine.ponder(&board, &moves, &reply, &limits(clocks));
        }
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

/// The result of a match, or of a part of it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Tally {
    /// A's wins, draws and losses.
    games: [u32; 3],
    /// Pairs of games, by A's half-points.
    pairs: [u32; 5],
    /// Games lost on time, by A and by B.
    time_losses: [u32; 2],
}

impl Tally {
    /// Adds a pair: A is White in the first game and Black in the second.
    fn add_pair(&mut self, first: Outcome, second: Outcome) {
        let mut half_points = 0;
        for (outcome, a_is) in [(first, Color::White), (second, Color::Black)] {
            let i = outcome.winner.map_or(1, |w| if w == a_is { 0 } else { 2 });
            if outcome.on_time {
                self.time_losses[if i == 2 { 0 } else { 1 }] += 1;
            }
            self.games[i] += 1;
            half_points += 2 - i;
        }
        self.pairs[half_points] += 1;
    }

    fn add(&mut self, other: &Tally) {
        let sum = |a: &mut [u32], b: &[u32]| a.iter_mut().zip(b).for_each(|(a, b)| *a += b);
        sum(&mut self.games, &other.games);
        sum(&mut self.pairs, &other.pairs);
        sum(&mut self.time_losses, &other.time_losses);
    }

    fn total(&self) -> u32 {
        self.games.iter().sum()
    }

    /// All numbers on one line, for `--save`.
    fn to_line(&self) -> String {
        let numbers = self.games.iter().chain(&self.pairs).chain(&self.time_losses);
        numbers.map(u32::to_string).collect::<Vec<_>>().join(" ")
    }

    fn from_line(line: &str) -> Option<Tally> {
        let numbers: Vec<u32> = line.split_whitespace().map(|n| n.parse().ok()).collect::<Option<_>>()?;
        let &[w, d, l, p0, p1, p2, p3, p4, a, b] = numbers.as_slice() else { return None };
        let tally = Tally { games: [w, d, l], pairs: [p0, p1, p2, p3, p4], time_losses: [a, b] };
        (tally.total() == 2 * tally.pairs.iter().sum::<u32>()).then_some(tally)
    }

    /// The LLR and the number of games, if the LLR has reached a bound.
    fn decision(&self, (elo0, elo1): (f64, f64)) -> Option<(f64, u32)> {
        let value = llr(&self.pairs, elo0, elo1);
        (value <= SPRT_BOUNDS.0 || value >= SPRT_BOUNDS.1).then_some((value, self.total()))
    }
}

/// Prints the result. `decision` is the LLR and game count when the SPRT ended.
fn report(tally: &Tally, clock: bool, sprt: Option<(f64, f64)>, decision: Option<(f64, u32)>) {
    let [w, d, l] = tally.games;
    let n = tally.total() as f64;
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
    if clock {
        let [a, b] = tally.time_losses;
        println!("Lost on time: A {a}, B {b}");
    }
    if let Some((elo0, elo1)) = sprt {
        let (lower, upper) = SPRT_BOUNDS;
        let bounds = format!("bounds {lower:.2}, {upper:.2}");
        match decision {
            Some((value, games)) => {
                let verdict = if value >= upper {
                    format!("H1 accepted: A is stronger by about {elo1} Elo or more")
                } else {
                    format!("H0 accepted: A does not gain {elo1} Elo")
                };
                println!("SPRT [{elo0}, {elo1}]: {verdict} (LLR {value:.2} after {games} games, {bounds})");
            }
            None => {
                let value = llr(&tally.pairs, elo0, elo1);
                println!("SPRT [{elo0}, {elo1}]: no decision yet, play more games (LLR {value:.2}, {bounds})");
            }
        }
    }
}

/// Adds up files written with `--save`.
fn total(files: &[String], sprt: Option<(f64, f64)>) {
    assert!(!files.is_empty(), "total needs files written with --save");
    let mut tally = Tally::default();
    for file in files {
        let text = std::fs::read_to_string(file).unwrap_or_else(|e| panic!("cannot read {file}: {e}"));
        tally.add(&Tally::from_line(&text).unwrap_or_else(|| panic!("{file} is not a match result")));
    }
    report(&tally, true, sprt, sprt.and_then(|bounds| tally.decision(bounds)));
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: match <engine A> <engine B> <games> <time> [threads] [--openings <file>] [--sprt <elo0> <elo1>] [--save <file>]; <time> is ms per move, or seconds like 5+0.05
       match total <file>... [--sprt <elo0> <elo1>]";
    let sprt = args.iter().position(|a| a == "--sprt").map(|i| {
        let hyp: Vec<f64> = args.drain(i..(i + 3).min(args.len())).skip(1).map(|v| v.parse().expect(usage)).collect();
        assert!(hyp.len() == 2 && hyp[0] < hyp[1], "{usage}; elo0 must be below elo1");
        (hyp[0], hyp[1])
    });
    if args.first().is_some_and(|a| a == "total") {
        return total(&args[1..], sprt);
    }
    let openings = args.iter().position(|a| a == "--openings").map(|i| {
        let file = args.drain(i..(i + 2).min(args.len())).nth(1).expect(usage);
        let text = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("cannot read {file}: {e}"));
        read_openings(&text).unwrap_or_else(|e| panic!("{file}: {e}"))
    });
    let save = args.iter().position(|a| a == "--save").map(|i| {
        args.drain(i..(i + 2).min(args.len())).nth(1).expect(usage)
    });
    assert!(args.len() >= 4, "{usage}");
    let pairs = args[2].parse::<usize>().unwrap().div_ceil(2);
    let pace = Pace::parse(&args[3]).expect(usage);
    let threads: usize = args.get(4).map_or(1, |t| t.parse().unwrap());
    let next = AtomicUsize::new(0);
    let done = AtomicBool::new(false);
    // LLR and game count when a bound was first crossed. Pairs already being
    // played still finish and count in the score, but not in the decision.
    let decision: Mutex<Option<(f64, u32)>> = Mutex::new(None);
    let tally = Mutex::new(Tally::default());
    let guesses = Mutex::new([[0; 2]; 2]);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let (mut a, mut b) = (Uci::start(&args[0], pace), Uci::start(&args[1], pace));
                while !done.load(Ordering::Relaxed) {
                    let pair = next.fetch_add(1, Ordering::Relaxed);
                    if pair >= pairs {
                        break;
                    }
                    let opening = match &openings {
                        Some(list) => list[pair % list.len()].clone(),
                        None => random_opening(),
                    };
                    let first = play(&mut a, &mut b, &opening, pace);
                    let second = play(&mut b, &mut a, &opening, pace);
                    let mut tally = tally.lock().unwrap();
                    tally.add_pair(first, second);
                    if let Some((elo0, elo1)) = sprt {
                        if tally.total() % 100 == 0 {
                            let ([w, d, l], value) = (tally.games, llr(&tally.pairs, elo0, elo1));
                            eprintln!("{} games: +{w} ={d} -{l}, LLR {value:.2}", tally.total());
                        }
                        if let Some(reached) = tally.decision((elo0, elo1)) {
                            decision.lock().unwrap().get_or_insert(reached);
                            done.store(true, Ordering::Relaxed);
                        }
                    }
                }
                let mut guesses = guesses.lock().unwrap();
                for (sum, engine) in guesses.iter_mut().zip([&a, &b]) {
                    sum.iter_mut().zip(engine.guesses).for_each(|(sum, n)| *sum += n);
                }
            });
        }
    });
    let tally = tally.into_inner().unwrap();
    if let Some(file) = save {
        std::fs::write(&file, tally.to_line() + "\n").unwrap_or_else(|e| panic!("cannot write {file}: {e}"));
    }
    report(&tally, matches!(pace, Pace::Clock(..)), sprt, decision.into_inner().unwrap());
    for (name, [all, right]) in ["A", "B"].iter().zip(guesses.into_inner().unwrap()) {
        if all > 0 {
            let percent = 100.0 * right as f64 / all as f64;
            println!("{name} pondered on the right move {right} of {all} times ({percent:.0}%)");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openings_files_are_valid() {
        for text in [include_str!("../openings/lichess.txt"), include_str!("../openings/unbalanced.txt")] {
            assert_eq!(read_openings(text).unwrap().len(), 4000);
        }
        assert!(read_openings("e2e4 e2e4").is_err());
        assert!(read_openings("# nothing").is_err());
    }

    #[test]
    fn results_can_be_split_and_added() {
        let game = |winner, on_time| Outcome { winner, on_time };
        let mut tally = Tally::default();
        // A wins as White on time and draws as Black; then loses both, one on time.
        tally.add_pair(game(Some(Color::White), true), game(None, false));
        tally.add_pair(game(Some(Color::Black), true), game(Some(Color::White), false));
        assert_eq!(tally, Tally { games: [1, 1, 2], pairs: [1, 0, 0, 1, 0], time_losses: [1, 1] });
        assert_eq!(Tally::from_line(&tally.to_line()), Some(tally.clone()));
        let mut sum = tally.clone();
        sum.add(&tally);
        assert_eq!(sum, Tally { games: [2, 2, 4], pairs: [2, 0, 0, 2, 0], time_losses: [2, 2] });
        for line in ["", "1 1 2 1 0 0 1 0 1", "1 1 3 1 0 0 1 0 1 1", "1 1 2 1 0 0 1 0 1 x"] {
            assert_eq!(Tally::from_line(line), None, "{line}");
        }
    }

    #[test]
    fn reads_the_expected_reply() {
        assert_eq!(expected_reply("bestmove e2e4 ponder e7e5\n"), Some("e7e5"));
        for line in ["bestmove e2e4\n", "bestmove e2e4 ponder\n", "bestmove 0000", ""] {
            assert_eq!(expected_reply(line), None, "{line:?}");
        }
    }

    #[test]
    fn reads_time_controls() {
        let ms = Duration::from_millis;
        assert_eq!(Pace::parse("50"), Some(Pace::Fixed(ms(50))));
        assert_eq!(Pace::parse("5+0.05"), Some(Pace::Clock(ms(5_000), ms(50))));
        assert_eq!(Pace::parse("60+0"), Some(Pace::Clock(ms(60_000), ms(0))));
        for text in ["", "0", "0+1", "5+", "+1", "-5+1", "5+-1", "1.5", "x"] {
            assert_eq!(Pace::parse(text), None, "{text}");
        }
    }
}
