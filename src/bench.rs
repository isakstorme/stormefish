//! `stormefish bench`: searches fixed positions to a fixed depth and prints the
//! nodes searched and the speed.
//!
//! The node count is the same on every run, so it acts as a fingerprint of the
//! search: if a change leaves it alone, the engine almost certainly plays as
//! before. It says nothing about which version is stronger. Compare counts from
//! the same kind of computer: the search rounds a logarithm, which could differ.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::thread;
use std::time::{Duration, Instant};

use crate::position::Position;
use crate::network::{Evaluator, output_for};
use crate::search::Searcher;
use crate::small_layers::{Shape, Trial};
use crate::time::Limits;

pub const DEFAULT_DEPTH: i32 = 14;
/// Fixed, because the table size affects the node count.
const HASH_MB: usize = 16;

/// Changing this list, `DEFAULT_DEPTH` or `HASH_MB` changes the node count, so
/// it can no longer be compared with earlier versions.
const POSITIONS: [&str; 20] = [
    // Openings
    "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
    "r1bqk1nr/pppp1ppp/2n5/2b1p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4",
    "r1bq1rk1/ppp1npbp/3p1np1/3Pp3/2P1P3/2N2N2/PP2BPPP/R1BQ1RK1 w - - 1 9",
    "r1bq1rk1/1p2bppp/p1nppn2/6B1/3NPP2/2N5/PPP1B1PP/R2Q1RK1 w - - 1 10",
    // Middlegames
    "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
    "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10",
    "rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8",
    "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1",
    "2rqk2r/6pp/p2bpn2/3pNb2/Np3P2/2P5/P4BPP/R2Q1RK1 w k - 0 17",
    "rnbqr1k1/pp3p2/6p1/6NP/2p1NPP1/3p1B2/PbPK4/R2Q3R b - - 0 20",
    "r4rk1/pb3ppp/8/1p1Pp1B1/8/qBnP2Q1/P1R2PPP/5K1R b - - 5 19",
    "1r5k/3q4/1P1p1b2/1R3pN1/4pPp1/r2nB3/3Q2PP/1R5K w - - 5 37",
    // Endgames
    "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
    "2r5/2P5/8/5pp1/2RK3p/6kP/6P1/8 w - - 0 45",
    "1K1k4/1P6/8/8/8/8/r7/2R5 w - - 0 1",
    "8/k7/3p4/p2P1p2/P2P1P2/8/8/K7 w - - 0 1",
    "5k2/5p2/4q1pp/2Q5/P2K1P2/8/8/8 b - - 2 45",
    "6b1/7p/3k4/5PPK/2p5/2B5/8/8 b - - 3 54",
    "8/8/2n2N2/8/6p1/5kPp/5P2/6K1 w - - 2 57",
    "8/8/8/8/6p1/4P1k1/8/5K2 w - - 0 68",
];

/// Searches every position to `depth` with one thread and prints the totals.
pub fn run(depth: i32) {
    let (nodes, time) = thread::Builder::new()
        .stack_size(32 << 20)
        .spawn(move || measure(depth))
        .expect("failed to start search thread")
        .join()
        .expect("search failed");
    println!("Depth: {depth}");
    println!("Nodes: {nodes}");
    println!("Speed: {:.0} nodes/second", nodes as f64 / time.as_secs_f64().max(1e-6));
}

/// Total nodes, and the time spent searching.
fn measure(depth: i32) -> (u64, Duration) {
    measure_with(depth, &mut None)
}

/// The same, with something else computed in place of the network's output.
fn measure_with(depth: i32, trial: &mut Option<Box<Trial>>) -> (u64, Duration) {
    let limits = Limits { depth: Some(depth), ..Default::default() };
    let mut searcher = Searcher::new(HASH_MB, Arc::new(AtomicBool::new(false)));
    searcher.evaluator.trial = trial.take();
    let (mut nodes, mut time) = (0, Duration::ZERO);
    for fen in POSITIONS {
        let board: Position = fen.parse().expect("invalid bench position");
        // Start each position afresh, so they do not affect one another.
        searcher.new_game();
        let start = Instant::now();
        searcher.search(&board, &[], &limits);
        time += start.elapsed();
        nodes += searcher.nodes();
    }
    *trial = searcher.evaluator.trial.take();
    (nodes, time)
}

/// Measures what small layers in the network would cost: see small_layers.rs. Each shape is
/// compared with the present output in `pairs` pairs of runs, one right after the other.
pub fn compare_layers(pairs: usize) {
    thread::Builder::new()
        .stack_size(32 << 20)
        .spawn(move || compare(pairs))
        .expect("failed to start search thread")
        .join()
        .expect("search failed");
}

fn compare(pairs: usize) {
    let mut trial = Some(Box::new(Trial::new()));
    let (nodes, _) = measure_with(DEFAULT_DEPTH, &mut trial);
    let scores = trial.as_ref().unwrap().scores.len();
    let [values, groups] = trial.as_ref().unwrap().active.map(|sum| 100.0 * sum / scores as f64);
    println!("Nodes: {nodes}, outputs: {scores}");
    println!("Products that are not zero with the present network: {values:.1}%, groups of four: {groups:.1}%");
    // As many as with the real values, to see what the mask itself costs.
    let real = Some(groups.round() as u64);

    let mut changes = vec![(Shape::Nothing, None)];
    for shape in [Shape::Small16x32, Shape::Small8x32] {
        changes.extend([None, real, Some(10), Some(30), Some(50), Some(75), Some(95)].map(|percent| (shape, percent)));
    }
    let mut run = |shape, percent| {
        trial.as_mut().unwrap().start(shape, percent);
        let (n, time) = measure_with(DEFAULT_DEPTH, &mut trial);
        assert_eq!((n, trial.as_ref().unwrap().used), (nodes, scores), "another search");
        time.as_secs_f64()
    };
    let mut times = vec![Vec::new(); changes.len()];
    let mut since = None;
    busy(&mut since);
    for pair in 0..pairs {
        for (&(shape, percent), times) in changes.iter().zip(&mut times) {
            // Each is first in half of its pairs.
            let (present, new);
            if pair % 2 == 0 {
                present = run(Shape::Present, None);
                new = run(shape, percent);
            } else {
                new = run(shape, percent);
                present = run(Shape::Present, None);
            }
            println!("run {shape:?} {percent:?} {present:.4} {new:.4} busy {:.2}", busy(&mut since));
            times.push((present, new));
        }
    }
    let quartiles = |mut numbers: Vec<f64>| {
        numbers.sort_by(f64::total_cmp);
        [1, 2, 3].map(|q| numbers[(numbers.len() - 1) * q / 4])
    };
    println!("Fewer nodes per second than now, and more time for each output: quartiles");
    for ((shape, percent), times) in changes.iter().zip(&times) {
        let slower = quartiles(times.iter().map(|(present, new)| 100.0 * (1.0 - present / new)).collect());
        let longer = quartiles(times.iter().map(|(present, new)| 1e9 * (new - present) / scores as f64).collect());
        println!("{shape:?}, {percent:?}% of groups: {slower:.1?} %, {longer:.1?} ns");
    }
    let all: Vec<f64> = times.iter().flatten().map(|(present, _)| nodes as f64 / present).collect();
    println!("Present: {:.0?} nodes/second", quartiles(all));

    // One output at a time, with everything in the cache.
    let mut evaluator = Evaluator::new(POSITIONS.len());
    let boards = POSITIONS.map(|fen| fen.parse::<Position>().expect("invalid bench position"));
    for (ply, board) in boards.iter().enumerate() {
        evaluator.evaluate(board, ply);
    }
    let mut trial = trial.unwrap();
    for (shape, percent) in [(Shape::Present, None)].into_iter().chain(changes) {
        let rounds = quartiles((0..101).map(|_| {
            trial.start(shape, percent);
            let start = Instant::now();
            for _ in 0..100 {
                for (ply, board) in boards.iter().enumerate() {
                    let side = board.side_to_move() as usize;
                    let hidden = evaluator.hidden(ply);
                    let output = output_for(board.occupied().len());
                    trial.score(&hidden[side], &hidden[1 - side], output, || evaluator.present(ply, board));
                }
            }
            1e9 * start.elapsed().as_secs_f64() / (100 * boards.len()) as f64
        }).collect());
        println!("Alone: {shape:?}, {percent:?}%: {rounds:.1?} ns");
    }
}

/// How many processors were busy on average since the last call, on Linux. Programs besides the
/// bench make the times less reliable.
fn busy(since: &mut Option<(Instant, f64)>) -> f64 {
    let stat = std::fs::read_to_string("/proc/stat").unwrap_or_default();
    // In hundredths of a second: user, nice, system, idle, waiting, and interrupts.
    let fields = stat.lines().next().unwrap_or_default().split_whitespace().skip(1).take(7);
    let numbers: Vec<f64> = fields.filter_map(|field| field.parse().ok()).collect();
    let used = (numbers.iter().sum::<f64>() - numbers.iter().skip(3).take(2).sum::<f64>()) / 100.0;
    let now = Instant::now();
    let (before, used_before) = since.replace((now, used)).unwrap_or((now, used));
    (used - used_before) / (now - before).as_secs_f64().max(1e-6)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_count_is_repeatable() {
        let (first, _) = measure(5);
        assert!(first > 0);
        assert_eq!(first, measure(5).0);
    }
}
