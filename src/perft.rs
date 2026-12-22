//! Perft: counts every position a fixed number of moves ahead. The right numbers
//! are known, so it shows whether the move generator is correct, and timing it
//! shows how fast it is.

use std::time::Instant;

use crate::position::Position;

/// The number of positions after `depth` moves. The last move is only counted,
/// not played, which is much faster.
pub fn perft(position: &Position, depth: u32) -> u64 {
    if depth == 0 {
        return 1;
    }
    let mut total = 0;
    if depth == 1 {
        position.generate_moves(|set| total += set.count() as u64);
        return total;
    }
    position.generate_moves(|set| {
        for mv in set.moves() {
            let mut next = position.clone();
            next.play(mv);
            total += perft(&next, depth - 1);
        }
    });
    total
}

/// Prints the count after each first move, which helps to track down a bug, then
/// the total and the speed.
pub fn run(position: &Position, depth: u32) {
    let start = Instant::now();
    let mut total = 0;
    for mv in position.legal_moves() {
        let mut next = position.clone();
        next.play(mv);
        let count = perft(&next, depth - 1);
        println!("{mv}: {count}");
        total += count;
    }
    let time = start.elapsed().as_secs_f64();
    println!("Total: {total}");
    println!("Time: {time:.3} s");
    println!("Speed: {:.0} positions/second", total as f64 / time.max(1e-6));
}
