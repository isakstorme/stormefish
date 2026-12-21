//! Play against Stormefish in a browser: cargo run --release --example play
//!
//! The page keeps the move list and sends it with each request, so the server
//! itself holds no game state. It only listens on this machine.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cozy_chess::util::{display_san_move, display_uci_move, parse_uci_move};
use cozy_chess::{Board, GameStatus};
use stormefish::book::Book;
use stormefish::eval::insufficient_material;
use stormefish::search::{Searcher, all_moves};
use stormefish::time::Limits;

const PAGE: &str = include_str!("play.html");
const ADDRESS: &str = "127.0.0.1:8123";

struct Game {
    board: Board,
    /// Hashes of all positions before the current one.
    earlier: Vec<u64>,
    sans: Vec<String>,
}

fn replay(moves: &str) -> Option<Game> {
    let mut game = Game { board: Board::default(), earlier: Vec::new(), sans: Vec::new() };
    for text in moves.split(',').filter(|m| !m.is_empty()) {
        let mv = parse_uci_move(&game.board, text).ok().filter(|&m| game.board.is_legal(m))?;
        game.sans.push(display_san_move(&game.board, mv).to_string());
        game.earlier.push(game.board.hash_without_ep());
        game.board.play(mv);
    }
    Some(game)
}

impl Game {
    fn result(&self) -> (&'static str, &'static str) {
        let key = self.board.hash_without_ep();
        match self.board.status() {
            GameStatus::Won if self.board.side_to_move() == cozy_chess::Color::White => {
                ("0-1", "Checkmate, Black wins")
            }
            GameStatus::Won => ("1-0", "Checkmate, White wins"),
            GameStatus::Drawn if all_moves(&self.board).is_empty() => {
                ("1/2-1/2", "Draw by stalemate")
            }
            GameStatus::Drawn => ("1/2-1/2", "Draw by the fifty-move rule"),
            _ if insufficient_material(&self.board) => ("1/2-1/2", "Draw, not enough material"),
            _ if self.earlier.iter().filter(|&&k| k == key).count() >= 2 => {
                ("1/2-1/2", "Draw by repetition")
            }
            _ => ("*", ""),
        }
    }

    fn json(&self) -> String {
        let quote = |items: Vec<String>| {
            items.iter().map(|s| format!("\"{s}\"")).collect::<Vec<_>>().join(",")
        };
        let (result, text) = self.result();
        let legal = if result == "*" { all_moves(&self.board) } else { Vec::new() };
        let legal = legal.iter().map(|&m| display_uci_move(&self.board, m).to_string()).collect();
        format!(
            r#"{{"fen":"{}","check":{},"result":"{result}","text":"{text}","legal":[{}],"sans":[{}]}}"#,
            self.board,
            !self.board.checkers().is_empty(),
            quote(legal),
            quote(self.sans.clone())
        )
    }
}

fn handle(mut stream: TcpStream, searcher: &Mutex<Searcher>, book: &Book) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request = String::new();
    reader.read_line(&mut request)?;
    let mut header = String::new();
    while reader.read_line(&mut header)? > 2 {
        header.clear();
    }

    let target = request.split(' ').nth(1).unwrap_or("/");
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let param = |name: &str| {
        query.split('&').filter_map(|p| p.split_once('=')).find(|p| p.0 == name).map_or("", |p| p.1)
    };
    let game = replay(param("moves"));
    let (status, kind, body) = match (path, game) {
        ("/", _) => ("200 OK", "text/html; charset=utf-8", PAGE.to_owned()),
        ("/state", Some(game)) => ("200 OK", "application/json", game.json()),
        ("/engine", Some(game)) if game.result().0 == "*" => {
            let ms = param("ms").parse::<u64>().unwrap_or(1000).clamp(10, 60_000);
            let limits =
                Limits { movetime: Some(Duration::from_millis(ms)), ..Default::default() };
            let mv = book.pick(&game.board).or_else(|| {
                let mut searcher = searcher.lock().unwrap();
                searcher.search(&game.board, &game.earlier, &limits).map(|r| r.0)
            });
            let mv = mv.map(|m| display_uci_move(&game.board, m).to_string()).unwrap_or_default();
            ("200 OK", "application/json", format!(r#"{{"move":"{mv}"}}"#))
        }
        _ => ("404 Not Found", "text/plain", "not found".to_owned()),
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn main() -> std::io::Result<()> {
    let searcher = Arc::new(Mutex::new(Searcher::new(128, Arc::default())));
    let book = Arc::new(Book::embedded());
    let listener = TcpListener::bind(ADDRESS)?;
    println!("Play at http://{ADDRESS} (Ctrl-C to stop)");
    for stream in listener.incoming().flatten() {
        let (searcher, book) = (searcher.clone(), book.clone());
        std::thread::Builder::new().stack_size(32 << 20).spawn(move || {
            let _ = handle(stream, &searcher, &book);
        })?;
    }
    Ok(())
}
