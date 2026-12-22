//! Compares the speed of our move generator with cozy-chess, by running the same
//! perft with both.
//!
//! cargo run --release --example compare_movegen
//!
//! "counting" only counts the last move, which measures generating moves.
//! "playing" plays it too, which is closer to what the engine does. The two
//! generators take turns, and the fastest of several runs counts: other programs
//! can only make a run slower. The totals must be equal.

use std::hint::black_box;
use std::time::Instant;

use cozy_chess::Board;
use stormefish::position::Position;

const RUNS: usize = 10;

const POSITIONS: [(&str, &str, u32); 5] = [
    ("start", "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", 5),
    ("tactical", "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1", 4),
    ("middlegame", "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10", 4),
    ("promotions", "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1", 4),
    ("endgame", "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1", 5),
];

fn cozy_perft<const PLAY_LAST: bool>(board: &Board, depth: u32) -> u64 {
    let mut total = 0;
    if depth == 0 {
        return 1;
    }
    if depth == 1 && !PLAY_LAST {
        board.generate_moves(|set| {
            total += set.len() as u64;
            false
        });
        return total;
    }
    board.generate_moves(|set| {
        for mv in set {
            let mut next = board.clone();
            next.play_unchecked(mv);
            total += cozy_perft::<PLAY_LAST>(black_box(&next), depth - 1);
        }
        false
    });
    total
}

fn our_perft<const PLAY_LAST: bool>(position: &Position, depth: u32) -> u64 {
    let mut total = 0;
    if depth == 0 {
        return 1;
    }
    if depth == 1 && !PLAY_LAST {
        position.generate_moves(|set| total += set.count() as u64);
        return total;
    }
    position.generate_moves(|set| {
        for mv in set.moves() {
            let mut next = position.clone();
            next.play(mv);
            total += our_perft::<PLAY_LAST>(black_box(&next), depth - 1);
        }
    });
    total
}

/// Millions of positions per second for cozy-chess and ours.
fn speeds(total: u64, cozy: impl Fn() -> u64, ours: impl Fn() -> u64) -> (f64, f64) {
    let speed = |run: &dyn Fn() -> u64| {
        let start = Instant::now();
        assert_eq!(run(), total, "the generators disagree");
        total as f64 / start.elapsed().as_secs_f64() / 1e6
    };
    (0..RUNS).fold((0.0, 0.0), |best, _| (best.0.max(speed(&cozy)), best.1.max(speed(&ours))))
}

fn main() {
    println!("Millions of positions per second; a ratio above 1 means ours is faster.\n");
    println!("{:12} {:^22}  {:^22}", "", "counting", "playing");
    println!("{:12} {:>6} {:>6} {:>8}  {:>6} {:>6} {:>8}", "", "cozy", "ours", "ratio", "cozy", "ours", "ratio");
    let mut products = [1.0; 2];
    for (name, fen, depth) in POSITIONS {
        let (board, position): (Board, Position) = (fen.parse().unwrap(), fen.parse().unwrap());
        let total = cozy_perft::<false>(&board, depth);
        let results = [
            speeds(total, || cozy_perft::<false>(&board, depth), || our_perft::<false>(&position, depth)),
            speeds(total, || cozy_perft::<true>(&board, depth), || our_perft::<true>(&position, depth)),
        ];
        print!("{name:12}");
        for ((cozy, ours), product) in results.into_iter().zip(&mut products) {
            print!(" {cozy:>6.0} {ours:>6.0} {:>8.2} ", ours / cozy);
            *product *= ours / cozy;
        }
        println!();
    }
    let average = products.map(|p: f64| p.powf(1.0 / POSITIONS.len() as f64));
    println!("{:12} {:>22.2}  {:>22.2}", "average", average[0], average[1]);
}
