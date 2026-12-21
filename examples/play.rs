//! Play against Stormefish in a browser: cargo run --release --example play
//!
//! The page keeps the move list and sends it with each request, so the server
//! itself holds no game state. It only listens on this machine.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use stormefish::book::Book;
use stormefish::game::replay;
use stormefish::search::Searcher;

const PAGE: &str = include_str!("play.html");
const ADDRESS: &str = "127.0.0.1:8123";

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
            let ms = param("ms").parse::<u64>().unwrap_or(1000);
            let json = game.engine_json(&mut searcher.lock().unwrap(), book, ms);
            ("200 OK", "application/json", json)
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
