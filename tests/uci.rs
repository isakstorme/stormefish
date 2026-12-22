//! Runs the engine binary and talks UCI to it, the way lichess-bot and chess GUIs do.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use cozy_chess::Board;
use cozy_chess::util::parse_uci_move;

struct Engine {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Engine {
    fn start() -> Engine {
        let mut child = Command::new(env!("CARGO_BIN_EXE_stormefish"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("cannot start the engine");
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Engine { child, input, output }
    }

    fn send(&mut self, line: &str) {
        writeln!(self.input, "{line}").unwrap();
    }

    /// Reads lines until one starts with `prefix`; returns all of them.
    fn until(&mut self, prefix: &str) -> Vec<String> {
        let mut lines = Vec::new();
        loop {
            let mut line = String::new();
            assert!(self.output.read_line(&mut line).unwrap() > 0, "engine quit; got {lines:?}");
            let line = line.trim_end().to_string();
            let done = line.starts_with(prefix);
            lines.push(line);
            if done {
                return lines;
            }
        }
    }

    /// Runs `go` and returns the engine's output, ending with the bestmove line.
    fn go(&mut self, position: &str, go: &str) -> Vec<String> {
        self.send(&format!("position {position}"));
        self.send(&format!("go {go}"));
        self.until("bestmove")
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = writeln!(self.input, "quit");
        let _ = self.child.wait();
    }
}

fn best_move(lines: &[String]) -> &str {
    lines.last().unwrap().split_whitespace().nth(1).unwrap()
}

#[test]
fn handshake_lists_options() {
    let mut engine = Engine::start();
    engine.send("uci");
    let lines = engine.until("uciok");
    assert!(lines.iter().any(|l| l.starts_with("id name Stormefish")));
    for option in ["Hash", "OwnBook", "Move Overhead"] {
        assert!(lines.iter().any(|l| l.starts_with(&format!("option name {option} "))), "{option}");
    }
    engine.send("isready");
    engine.until("readyok");
}

#[test]
fn plays_legal_moves_through_a_game() {
    let mut engine = Engine::start();
    engine.send("ucinewgame");
    let mut board = Board::default();
    let mut moves: Vec<String> = Vec::new();
    for _ in 0..12 {
        let lines = engine.go(&format!("startpos moves {}", moves.join(" ")), "movetime 20");
        let text = best_move(&lines).to_string();
        let mv = parse_uci_move(&board, &text).unwrap_or_else(|e| panic!("{text}: {e:?}"));
        assert!(board.is_legal(mv), "illegal move {text} in {board}");
        board.play(mv);
        moves.push(text);
    }
}

#[test]
fn uses_the_book_only_when_playing() {
    let mut engine = Engine::start();
    let lines = engine.go("startpos", "wtime 60000 btime 60000");
    assert!(lines.contains(&"info string book move".to_string()), "{lines:?}");

    // Analysis to a fixed depth searches instead.
    let lines = engine.go("startpos", "depth 3");
    assert!(!lines.iter().any(|l| l.contains("book move")), "{lines:?}");

    engine.send("setoption name OwnBook value false");
    let lines = engine.go("startpos", "movetime 50");
    assert!(!lines.iter().any(|l| l.contains("book move")), "{lines:?}");
}

#[test]
fn finds_mate_in_one() {
    let mut engine = Engine::start();
    let lines = engine.go("fen 6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1", "depth 4");
    assert_eq!(best_move(&lines), "a1a8");
}

#[test]
fn stop_ends_an_infinite_search() {
    let mut engine = Engine::start();
    engine.send("position startpos");
    engine.send("go infinite");
    std::thread::sleep(std::time::Duration::from_millis(100));
    engine.send("stop");
    let lines = engine.until("bestmove");
    assert_ne!(best_move(&lines), "0000");
}

#[test]
fn answers_with_null_move_when_mated() {
    let mut engine = Engine::start();
    let lines = engine.go("startpos moves f2f3 e7e5 g2g4 d8h4", "depth 2");
    assert_eq!(best_move(&lines), "0000");
}

#[test]
fn bench_prints_nodes_and_speed() {
    let bench = |depth: &str| {
        Command::new(env!("CARGO_BIN_EXE_stormefish")).args(["bench", depth]).output().unwrap()
    };
    let output = String::from_utf8(bench("3").stdout).unwrap();
    let lines: Vec<&str> = output.lines().collect();
    assert_eq!(lines[0], "Depth: 3");
    assert!(lines[1].strip_prefix("Nodes: ").unwrap().parse::<u64>().unwrap() > 0);
    assert!(lines[2].starts_with("Speed: "));
    assert!(!bench("nonsense").status.success());
}
