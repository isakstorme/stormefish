//! Evaluation with a neural network (NNUE), trained on games of Leela Chess Zero, or only on
//! Stormefish's own games if built with `--features own-games`.
//!
//! The network is (768 -> HIDDEN)x2 -> 8. An input is one if a certain piece stands on a
//! certain square. The hidden values are the sums of the weights of those inputs, and
//! exist twice: as seen by White and by Black. The score is computed from both, by one of
//! the outputs. The number of pieces decides which, so that the network can judge openings
//! and endgames differently. The idea is known as output buckets, and comes from the
//! documentation of the trainer, bullet.
//!
//! A move changes only two to four inputs, so the hidden values are not computed again
//! for each position: they are copied from a similar position and updated. This idea is
//! what makes such networks fast enough (Yu Nasu, "Efficiently Updatable Neural-Network
//! based Evaluation Functions for Computer Shogi", 2018).

use crate::bitboard::BitBoard;
use crate::position::Position;
use crate::types::{Color, Piece, Square};

/// The file with the weights, and what belongs to it.
#[cfg(not(feature = "own-games"))]
#[macro_use]
mod chosen {
    macro_rules! network_file { () => { "network.bin" }; }
    /// The number of hidden values, for each side. For a network of another size, change
    /// this and replace the file: see training/README.md.
    pub const HIDDEN: usize = 1024;
    /// Converts the output to centipawns. Training used 400, but this network then gives
    /// about twice the scores of the first ones, for which the search has its margins.
    pub const SCALE: i64 = 180;
}
#[cfg(feature = "own-games")]
#[macro_use]
mod chosen {
    macro_rules! network_file { () => { "network-own-games.bin" }; }
    pub const HIDDEN: usize = 256;
    pub const SCALE: i64 = 400;
}
use chosen::{HIDDEN, SCALE};

/// The file as it is, to tell networks apart.
pub const FILE: &[u8] = include_bytes!(network_file!());

/// So many hidden values are updated at once: with AVX2, they fit in half the registers.
const BLOCK: usize = 128;
const _: () = assert!(HIDDEN % BLOCK == 0, "HIDDEN must be a multiple of BLOCK");
/// One is this number in the hidden values and in the output weights.
const QA: i32 = 255;
const QB: i32 = 64;
/// Each output is for four numbers of pieces: 2 to 5, 6 to 9, and so on. The last one is
/// only for 30 to 32. The trainer has the same rule.
const OUTPUTS: usize = 8;
const PIECES_PER_OUTPUT: usize = 32 / OUTPUTS;
/// Keeps scores away from those that mean mate.
pub(crate) const MAX_SCORE: i64 = 20_000;

type Values = [i16; HIDDEN];

/// The file from the trainer: whole numbers of 2 bytes, lowest byte first.
#[repr(C, align(64))]
struct Network {
    inputs: [Values; 768],
    biases: Values,
    /// For each output: for the hidden values of the side to move, then of the other side.
    outputs: [[Values; 2]; OUTPUTS],
    output_biases: [i16; OUTPUTS],
}

#[cfg(target_endian = "big")]
compile_error!("the network is stored with the lowest byte first");

const _: () = assert!(
    FILE.len() == size_of::<Network>(),
    "HIDDEN in src/network.rs does not fit the size of the network's file, or it does not have 8 outputs",
);

// Safety: every field is an i16, for which any bytes are valid, and the compiler checks
// that the sizes are equal.
static NETWORK: Network = unsafe { std::mem::transmute(*include_bytes!(network_file!())) };

impl Network {
    /// The score for the side to move, before `SCALE`, from the hidden values as seen by
    /// White and by Black.
    fn unscaled_score(&self, [white, black]: &[Values; 2], board: &Position) -> i64 {
        let chosen = output_for(board.occupied().len());
        let weights = &self.outputs[chosen];
        let sum = match board.side_to_move() {
            Color::White => output(white, black, weights),
            Color::Black => output(black, white, weights),
        };
        // Squaring multiplied by QA twice, so divide by it once here.
        sum / QA as i64 + self.output_biases[chosen] as i64
    }
}

/// Which output to use with so many pieces on the board, kings and pawns included.
fn output_for(pieces: usize) -> usize {
    (pieces - 2) / PIECES_PER_OUTPUT
}

/// The hidden values of a position.
#[derive(Clone)]
#[repr(align(64))]
struct Hidden {
    /// As seen by White and by Black.
    values: [Values; 2],
    board: Position,
}

/// The empty board.
static EMPTY: Hidden = Hidden { values: [NETWORK.biases; 2], board: Position::EMPTY };

/// The inputs for a piece on a square, as seen by White and by Black. Each sees its own
/// pieces first, and the board from its own side.
fn inputs(color: Color, piece: Piece, sq: Square) -> [u16; 2] {
    let input = |other_side: bool, sq: usize| 384 * other_side as usize + 64 * piece as usize + sq;
    [
        input(color == Color::Black, sq.index()) as u16,
        input(color == Color::White, sq.index() ^ 56) as u16,
    ]
}

/// Inputs that differ between two positions: at most all 32 of each.
struct Changes {
    list: [[u16; 2]; 32],
    len: usize,
}

impl Changes {
    /// The inputs of the pieces that a position has on these squares.
    fn new(board: &Position, squares: BitBoard) -> Changes {
        let mut changes = Changes { list: [[0; 2]; 32], len: 0 };
        for color in [Color::White, Color::Black] {
            for sq in squares & board.colors(color) {
                let piece = board.piece_on(sq).expect("the squares match the bitboards");
                changes.list[changes.len] = inputs(color, piece, sq);
                changes.len += 1;
            }
        }
        changes
    }

    fn as_slice(&self) -> &[[u16; 2]] {
        &self.list[..self.len]
    }
}

/// Evaluates positions, and remembers the hidden values of the last one at each ply.
pub struct Evaluator {
    plies: Vec<Hidden>,
}

impl Evaluator {
    /// For positions at plies 0 to `max_ply`.
    pub fn new(max_ply: usize) -> Evaluator {
        Evaluator { plies: vec![EMPTY.clone(); max_ply + 1] }
    }

    /// The score in centipawns for the side to move. Any `ply` gives the same score, but
    /// it is fastest when the parent of the position was evaluated at `ply - 1`.
    pub fn evaluate(&mut self, board: &Position, ply: usize) -> i32 {
        self.update(board, ply);
        let score = NETWORK.unscaled_score(&self.plies[ply].values, board);
        let score = score * SCALE / (QA * QB) as i64;
        score.clamp(-MAX_SCORE, MAX_SCORE) as i32
    }

    /// Makes the hidden values at `ply` those of this position.
    fn update(&mut self, board: &Position, ply: usize) {
        if board.changed_squares(&self.plies[ply].board).is_empty() {
            return;
        }
        // Start from the parent. If it was not evaluated, another position is at its ply,
        // and its own parent may be closer. If nothing is close, start from nothing.
        let (before, rest) = self.plies.split_at_mut(ply);
        let mut from = &EMPTY;
        let mut changed = board.occupied();
        for earlier in before.iter().rev().take(2) {
            let squares = board.changed_squares(&earlier.board);
            if squares.len() < changed.len() {
                (from, changed) = (earlier, squares);
            }
            // One move changes at most four squares.
            if changed.len() <= 4 {
                break;
            }
        }
        let added = Changes::new(board, changed);
        let removed = Changes::new(&from.board, changed);
        let to = &mut rest[0];
        to.board = board.clone();
        for side in 0..2 {
            let to = &mut to.values[side];
            change(&from.values[side], added.as_slice(), removed.as_slice(), side, to);
        }
    }
}

/// Defines a function twice: for any processor, and for those with AVX2, where the
/// compiler can handle 16 numbers at a time. Which one to use is decided when it runs.
macro_rules! fast {
    ($(#[$doc:meta])* fn $name:ident($($arg:ident: $type:ty),* $(,)?) $(-> $result:ty)? $body:block) => {
        $(#[$doc])*
        fn $name($($arg: $type),*) $(-> $result)? {
            #[inline(always)]
            fn plain($($arg: $type),*) $(-> $result)? $body

            #[cfg(target_arch = "x86_64")]
            {
                #[target_feature(enable = "avx2")]
                fn avx2($($arg: $type),*) $(-> $result)? {
                    plain($($arg),*)
                }
                if is_x86_feature_detected!("avx2") {
                    // Safety: the processor has AVX2.
                    return unsafe { avx2($($arg),*) };
                }
            }
            plain($($arg),*)
        }
    };
}

fast! {
    /// Copies hidden values, with the weights of some pieces added and others removed.
    fn change(
        from: &Values,
        added: &[[u16; 2]],
        removed: &[[u16; 2]],
        side: usize,
        to: &mut Values,
    ) {
        // One block after the other, so that the values stay in registers until all pieces
        // are handled. This is much faster for the larger networks.
        for (block, to) in to.as_chunks_mut::<BLOCK>().0.iter_mut().enumerate() {
            let mut values = from.as_chunks::<BLOCK>().0[block];
            for inputs in added {
                let weights = &NETWORK.inputs[inputs[side] as usize].as_chunks::<BLOCK>().0[block];
                for i in 0..BLOCK {
                    values[i] += weights[i];
                }
            }
            for inputs in removed {
                let weights = &NETWORK.inputs[inputs[side] as usize].as_chunks::<BLOCK>().0[block];
                for i in 0..BLOCK {
                    values[i] -= weights[i];
                }
            }
            *to = values;
        }
    }
}

/// Limits each hidden value to 0..=QA, squares it and multiplies by its weight. The
/// test `numbers_stay_in_range` checks that the total of each side fits in an i32.
fn output(us: &Values, them: &Values, weights: &[Values; 2]) -> i64 {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") {
        // Safety: the processor has AVX2.
        return unsafe { output_avx2(us, them, weights) };
    }
    output_plain(us, them, weights)
}

fn output_plain(us: &Values, them: &Values, weights: &[Values; 2]) -> i64 {
    let mut total = 0;
    for (values, weights) in [us, them].into_iter().zip(weights) {
        let mut sum = 0;
        for i in 0..HIDDEN {
            let value = values[i].clamp(0, QA as i16);
            // At most 255 * 127, so it fits in an i16, which is faster.
            sum += (value * weights[i]) as i32 * value as i32;
        }
        total += sum as i64;
    }
    total
}

/// The same as `output_plain`, for which the compiler handles only 8 numbers at a time.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn output_avx2(us: &Values, them: &Values, weights: &[Values; 2]) -> i64 {
    use std::arch::x86_64::*;
    let zero = _mm256_setzero_si256();
    let one = _mm256_set1_epi16(QA as i16);
    let mut total = 0;
    for (values, weights) in [us, them].into_iter().zip(weights) {
        let mut sums = zero;
        for (values, weights) in values.as_chunks::<16>().0.iter().zip(weights.as_chunks::<16>().0) {
            // Safety: both are 16 numbers of 2 bytes, and need no alignment.
            let (values, weights) = unsafe {
                (_mm256_loadu_si256(values.as_ptr().cast()), _mm256_loadu_si256(weights.as_ptr().cast()))
            };
            let values = _mm256_min_epi16(_mm256_max_epi16(values, zero), one);
            let products = _mm256_mullo_epi16(values, weights);
            // Multiplies again, and adds the results in pairs.
            sums = _mm256_add_epi32(sums, _mm256_madd_epi16(products, values));
        }
        // Safety: any bytes are valid numbers.
        let sums: [i32; 8] = unsafe { std::mem::transmute(sums) };
        total += sums.iter().sum::<i32>() as i64;
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The score, computed from the definition, without updates or shortcuts.
    fn slow_score(board: &Position) -> i32 {
        let us = board.side_to_move();
        // The last number of pieces for each output but the last.
        let output = [5, 9, 13, 17, 21, 25, 29].iter().filter(|&&n| board.occupied().len() > n).count();
        let mut sum = 0;
        for (side, weights) in [us, !us].into_iter().zip(&NETWORK.outputs[output]) {
            for i in 0..HIDDEN {
                let mut value = NETWORK.biases[i] as i64;
                for sq in board.occupied() {
                    let piece = board.piece_on(sq).unwrap() as usize;
                    let other = 384 * (board.color_on(sq) != Some(side)) as usize;
                    let turned = if side == Color::White { sq.index() } else { sq.index() ^ 56 };
                    value += NETWORK.inputs[other + 64 * piece + turned][i] as i64;
                }
                sum += value.clamp(0, 255).pow(2) * weights[i] as i64;
            }
        }
        ((sum / 255 + NETWORK.output_biases[output] as i64) * SCALE / (255 * 64)) as i32
    }

    fn puzzles() -> impl Iterator<Item = Position> {
        let lines = include_str!("../puzzles/lichess.csv").lines().skip(1);
        lines.map(|line| line.split(',').nth(1).unwrap().parse().unwrap())
    }

    #[test]
    fn scores_match_the_definition() {
        let mut evaluator = Evaluator::new(1);
        for board in puzzles() {
            // Follows an unrelated position, and then its parent.
            assert_eq!(evaluator.evaluate(&board, 0), slow_score(&board), "{board}");
            for mv in board.legal_moves() {
                let mut next = board.clone();
                next.play(mv);
                assert_eq!(evaluator.evaluate(&next, 1), slow_score(&next), "{board} {mv}");
            }
        }
    }

    /// Computed from the trainer's file by a separate program.
    #[test]
    fn known_scores() {
        for (fen, normal, own_games) in [
            ("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", 38, 51),
            ("rnb1kbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", 1661, 1421),
            ("rnb1kbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 1", -1582, -1313),
            ("r4rk1/pp3ppp/2n5/3p4/3P4/2N5/PP3PPP/R4RK1 w - - 0 1", 17, 36),
            ("4k3/pp3p2/4r3/8/8/4R3/PP3P2/4K1N1 b - - 0 1", -588, -487),
            ("4k3/8/8/8/8/8/4P3/4K3 w - - 0 1", 80, 373),
        ] {
            let score = if cfg!(feature = "own-games") { own_games } else { normal };
            assert_eq!(Evaluator::new(0).evaluate(&fen.parse().unwrap(), 0), score, "{fen}");
        }
    }

    #[test]
    fn the_number_of_pieces_chooses_the_output() {
        for (output, pieces) in [2..=5, 6..=9, 10..=13, 14..=17, 18..=21, 22..=25, 26..=29, 30..=32]
            .into_iter()
            .enumerate()
        {
            for pieces in pieces {
                assert_eq!(output_for(pieces), output, "{pieces}");
            }
        }
    }

    /// A made-up network whose outputs differ, in the order of the file. The trainer's test
    /// with this name has the same network and the same scores. Only the first 128 hidden
    /// values are used, so the scores do not depend on `HIDDEN`.
    #[test]
    fn made_up_network() {
        let row = |weight: &dyn Fn(usize) -> usize, middle: i16| -> Values {
            std::array::from_fn(|i| if i < 128 { weight(i) as i16 - middle } else { 0 })
        };
        let mut file = Vec::new();
        for input in 0..768 {
            file.extend(row(&|i| (input * 7 + i * 13) % 61, 30));
        }
        file.extend(row(&|i| i * 5 % 101, 0));
        for output in 0..8 {
            for side in 0..2 {
                file.extend(row(&|i| (output * 37 + side * 53 + i * 29) % 127, 63));
            }
        }
        file.extend((0..8).map(|output| 1000 * output - 3000));

        #[repr(align(64))]
        struct Line(#[allow(dead_code)] [i16; 32]);
        file.resize(file.len().next_multiple_of(32), 0);
        let lines: Vec<Line> = file.as_chunks().0.iter().map(|line| Line(*line)).collect();
        assert_eq!(size_of_val(&lines[..]), size_of::<Network>());
        // Safety: the size and alignment are right, and any numbers are valid.
        let network = unsafe { &*lines.as_ptr().cast::<Network>() };

        for (fen, score) in [
            ("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", -5575),
            ("r1bqkb1r/pppp1ppp/2n5/8/4n3/5N2/PPP2PPP/RNBQKB1R w KQkq - 0 1", 4673),
            ("r1bq1rk1/ppp2ppp/8/3p4/3P4/8/PPP2PPP/R1BQ1RK1 b - - 0 1", 11500),
            ("r4rk1/pp3ppp/2n5/3p4/3P4/2N5/PP3PPP/R4RK1 w - - 0 1", -10795),
            ("4r1k1/pp3ppp/8/3p4/3P4/8/PP3PPP/4R1K1 b - - 0 1", 23837),
            ("4k3/pp3p2/4r3/8/8/4R3/PP3P2/4K1N1 b - - 0 1", -9466),
            ("4k3/p4r2/8/8/8/8/P4R2/4K3 w - - 0 1", 6317),
            ("4k3/8/8/8/8/8/4P3/4K3 b - - 0 1", 1106),
        ] {
            let board: Position = fen.parse().unwrap();
            let mut values = [network.biases; 2];
            for inputs in Changes::new(&board, board.occupied()).as_slice() {
                for side in 0..2 {
                    for i in 0..HIDDEN {
                        values[side][i] += network.inputs[inputs[side] as usize][i];
                    }
                }
            }
            assert_eq!(network.unscaled_score(&values, &board), score, "{fen}");
        }
    }

    #[test]
    fn plain_and_avx2_give_the_same_output() {
        let mut evaluator = Evaluator::new(0);
        for board in puzzles() {
            evaluator.evaluate(&board, 0);
            let [white, black] = &evaluator.plies[0].values;
            for weights in &NETWORK.outputs {
                assert_eq!(output(white, black, weights), output_plain(white, black, weights), "{board}");
            }
        }
        for value in [i16::MIN, -1, 0, 1, 254, 255, 256, i16::MAX] {
            let values = std::array::from_fn(|i| if i % 3 == 0 { 255 } else { value });
            for weights in &NETWORK.outputs {
                assert_eq!(output(&values, &values, weights), output_plain(&values, &values, weights), "{value}");
            }
        }
    }

    #[test]
    fn numbers_stay_in_range() {
        // The output weights allow the short multiplication in `output`.
        for weights in NETWORK.outputs.as_flattened() {
            assert!(weights.iter().all(|w| (-127..=127).contains(w)));
            // The sum is largest if the values are QA where the weight is positive and 0
            // elsewhere, and smallest the other way around. Any part of it is in between.
            for sign in [1, -1] {
                let total: i64 = weights.iter().map(|&w| (sign * w as i64).max(0)).sum();
                assert!(total * (QA * QA) as i64 <= i32::MAX as i64);
            }
        }
        // No 32 pieces can make a hidden value too large for an i16, also when up to 31
        // others are added before they are removed.
        for i in 0..HIDDEN {
            let largest = NETWORK.inputs.iter().map(|w| (w[i] as i32).abs()).max().unwrap();
            assert!(63 * largest + (NETWORK.biases[i] as i32).abs() <= i16::MAX as i32);
        }
    }
}
