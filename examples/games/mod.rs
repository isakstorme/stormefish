//! Plays games between UCI engines. Shared by `match.rs` and `tune.rs`.

use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use stormefish::eval::insufficient_material;
use stormefish::movegen::Status;
use stormefish::position::Position;
use stormefish::types::Color;

/// How long the engines may think.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pace {
    /// The same time for every move.
    Fixed(Duration),
    /// A clock for each side: the starting time and the increment per move.
    Clock(Duration, Duration),
}

impl Pace {
    /// "50" is milliseconds per move, "5+0.05" is a clock in seconds.
    pub fn parse(text: &str) -> Option<Pace> {
        let seconds = |text: &str| Duration::try_from_secs_f64(text.parse().ok()?).ok();
        let pace = match text.split_once('+') {
            Some((base, increment)) => Pace::Clock(seconds(base)?, seconds(increment)?),
            None => Pace::Fixed(Duration::from_millis(text.parse().ok()?)),
        };
        let (Pace::Fixed(time) | Pace::Clock(time, _)) = pace;
        (!time.is_zero()).then_some(pace)
    }
}

pub struct Uci {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    /// From the option `Ponder=true`.
    ponders: bool,
    /// While it ponders: the moves of the game, ending with the reply it expects.
    pondering: Option<Vec<String>>,
    /// How many times it pondered and the opponent then moved, and how many of these
    /// guesses were right.
    pub guesses: [u32; 2],
}

impl Uci {
    pub fn start(spec: &str, pace: Pace) -> Self {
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

    pub fn send(&mut self, line: &str) {
        writeln!(self.input, "{line}").expect("engine died");
    }

    pub fn wait_for(&mut self, prefix: &str) -> String {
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
pub fn expected_reply(line: &str) -> Option<&str> {
    let mut words = line.split_whitespace().skip(2);
    (words.next() == Some("ponder")).then(|| words.next())?
}

impl Drop for Uci {
    fn drop(&mut self) {
        let _ = writeln!(self.input, "quit");
        let _ = self.child.wait();
    }
}

pub fn random(n: usize) -> usize {
    RandomState::new().hash_one(0u8) as usize % n
}

/// Reads openings, one line of UCI moves each, and shuffles them.
pub fn read_openings(text: &str) -> Result<Vec<Vec<String>>, String> {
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
pub fn random_opening() -> Vec<String> {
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
pub struct Outcome {
    /// `None` for a draw.
    pub winner: Option<Color>,
    /// The loser ran out of time.
    pub on_time: bool,
}

pub fn play(white: &mut Uci, black: &mut Uci, opening: &[String], pace: Pace) -> Outcome {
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
