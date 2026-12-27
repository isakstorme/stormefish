//! Evaluation with a neural network (NNUE), trained on Stormefish's own games.
//!
//! The network is (768 -> 128)x2 -> 1. An input is one if a certain piece stands on a
//! certain square. The 128 hidden values are the sums of the weights of those inputs,
//! and exist twice: as seen by White and by Black. The score is computed from both.
//!
//! A move changes only two to four inputs, so the hidden values are not computed again
//! for each position: they are copied from a similar position and updated. This idea is
//! what makes such networks fast enough (Yu Nasu, "Efficiently Updatable Neural-Network
//! based Evaluation Functions for Computer Shogi", 2018).

use crate::bitboard::BitBoard;
use crate::position::Position;
use crate::types::{Color, Piece, Square};

const HIDDEN: usize = 128;
/// One is this number in the hidden values and in the output weights.
const QA: i32 = 255;
const QB: i32 = 64;
/// Converts the output to centipawns.
const SCALE: i64 = 400;
/// Keeps scores away from those that mean mate.
const MAX_SCORE: i64 = 20_000;

type Values = [i16; HIDDEN];

/// The file from the trainer: whole numbers of 2 bytes, lowest byte first.
#[repr(C, align(64))]
struct Network {
    inputs: [Values; 768],
    biases: Values,
    /// For the hidden values of the side to move, then of the other side.
    outputs: [Values; 2],
    bias: i16,
}

#[cfg(target_endian = "big")]
compile_error!("the network is stored with the lowest byte first");

// Safety: every field is an i16, for which any bytes are valid, and the compiler checks
// that the sizes are equal.
static NETWORK: Network = unsafe { std::mem::transmute(*include_bytes!("network.bin")) };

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
        let [white, black] = &self.plies[ply].values;
        let sum = match board.side_to_move() {
            Color::White => output(white, black),
            Color::Black => output(black, white),
        };
        // Squaring multiplied by QA twice, so divide by it once here.
        let score = (sum / QA + NETWORK.bias as i32) as i64 * SCALE / (QA * QB) as i64;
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
        *to = *from;
        for inputs in added {
            let weights = &NETWORK.inputs[inputs[side] as usize];
            for i in 0..HIDDEN {
                to[i] += weights[i];
            }
        }
        for inputs in removed {
            let weights = &NETWORK.inputs[inputs[side] as usize];
            for i in 0..HIDDEN {
                to[i] -= weights[i];
            }
        }
    }
}

fast! {
    /// Limits each hidden value to 0..=QA, squares it and multiplies by its weight. The
    /// total fits in an i32, because the output weights are at most 127.
    fn output(us: &Values, them: &Values) -> i32 {
        let mut sum = 0;
        for (values, weights) in [us, them].into_iter().zip(&NETWORK.outputs) {
            for i in 0..HIDDEN {
                let value = values[i].clamp(0, QA as i16);
                // At most 255 * 127, so it fits in an i16, which is faster.
                sum += (value * weights[i]) as i32 * value as i32;
            }
        }
        sum
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The score, computed from the definition, without updates or shortcuts.
    fn slow_score(board: &Position) -> i32 {
        let us = board.side_to_move();
        let mut sum = 0;
        for (side, outputs) in [us, !us].into_iter().zip(&NETWORK.outputs) {
            for i in 0..HIDDEN {
                let mut value = NETWORK.biases[i] as i64;
                for sq in board.occupied() {
                    let piece = board.piece_on(sq).unwrap() as usize;
                    let other = 384 * (board.color_on(sq) != Some(side)) as usize;
                    let turned = if side == Color::White { sq.index() } else { sq.index() ^ 56 };
                    value += NETWORK.inputs[other + 64 * piece + turned][i] as i64;
                }
                sum += value.clamp(0, 255).pow(2) * outputs[i] as i64;
            }
        }
        ((sum / 255 + NETWORK.bias as i64) * 400 / (255 * 64)) as i32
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
        for (fen, score) in [
            ("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", 41),
            ("rnb1kbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", 1278),
            ("rnb1kbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 1", -1192),
            ("4k3/8/8/8/8/8/4P3/4K3 w - - 0 1", 46),
        ] {
            assert_eq!(Evaluator::new(0).evaluate(&fen.parse().unwrap(), 0), score, "{fen}");
        }
    }

    #[test]
    fn numbers_stay_in_range() {
        // The output weights allow the short multiplication and sum in `output`.
        assert!(NETWORK.outputs.as_flattened().iter().all(|w| w.abs() <= 127));
        // No 32 pieces can make a hidden value too large for an i16.
        for i in 0..HIDDEN {
            let largest = NETWORK.inputs.iter().map(|w| (w[i] as i32).abs()).max().unwrap();
            assert!(32 * largest + (NETWORK.biases[i] as i32).abs() <= i16::MAX as i32);
        }
    }
}
