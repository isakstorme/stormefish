//! Stormefish in the browser. Build with `scripts/build_wasm.sh`.
//!
//! The module imports `env.stormefish_now() -> f64` (milliseconds, such as
//! `performance.now()`) and exports a small string interface, so no binding
//! generator is needed:
//!
//! - `input(len) -> ptr`: room for `len` bytes of UTF-8 input; write the
//!   comma-separated UCI moves of the game there.
//! - `state(len) -> ptr` and `engine(len, ms) -> ptr`: read that input and
//!   return a pointer to JSON, whose length `output_len()` gives. `state`
//!   answers like `examples/play.rs`'s `/state`, `engine` like its `/engine`.
//!
//! A search blocks until it is done, so run the module in a Web Worker.

use std::cell::RefCell;
use std::sync::Arc;

use stormefish::book::Book;
use stormefish::game::replay;
use stormefish::search::Searcher;

/// Table size in MB: plenty for searches of a few seconds, and small enough
/// for phones.
const HASH_MB: usize = 32;

struct Engine {
    searcher: Searcher,
    book: Book,
    input: Vec<u8>,
    output: String,
}

thread_local! {
    static ENGINE: RefCell<Engine> = RefCell::new(Engine {
        searcher: Searcher::new(HASH_MB, Arc::default()),
        book: Book::embedded(),
        input: Vec::new(),
        output: String::new(),
    });
}

fn answer(len: usize, respond: impl FnOnce(&mut Engine, &str) -> String) -> *const u8 {
    ENGINE.with_borrow_mut(|engine| {
        let input = std::mem::take(&mut engine.input);
        let moves = std::str::from_utf8(&input[..len.min(input.len())]).unwrap_or("");
        let moves = moves.to_owned();
        engine.output = respond(engine, &moves);
        engine.input = input;
        engine.output.as_ptr()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn input(len: usize) -> *mut u8 {
    ENGINE.with_borrow_mut(|engine| {
        engine.input.resize(len, 0);
        engine.input.as_mut_ptr()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn state(len: usize) -> *const u8 {
    answer(len, |_, moves| match replay(moves) {
        Some(game) => game.json(),
        None => r#"{"error":"illegal move"}"#.to_owned(),
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn engine(len: usize, ms: u32) -> *const u8 {
    answer(len, |engine, moves| match replay(moves) {
        Some(game) if game.result().0 == "*" => {
            game.engine_json(&mut engine.searcher, &engine.book, ms as u64)
        }
        Some(_) => r#"{"move":""}"#.to_owned(),
        None => r#"{"error":"illegal move"}"#.to_owned(),
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn output_len() -> usize {
    ENGINE.with_borrow(|engine| engine.output.len())
}

/// Starts a new game: forgets the search table and history.
#[unsafe(no_mangle)]
pub extern "C" fn new_game() {
    ENGINE.with_borrow_mut(|engine| engine.searcher.new_game());
}
