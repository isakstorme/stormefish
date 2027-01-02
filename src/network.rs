//! Evaluation with a neural network (NNUE), trained on games of Leela Chess Zero, or only on
//! Stormefish's own games if built with `--features own-games`.
//!
//! The network is (768 x BUCKETS -> HIDDEN)x2 -> 8. An input is one if a certain piece stands
//! on a certain square, while the own king stands in a certain area of the board. The hidden
//! values are the sums of the weights of those inputs, and exist twice: as seen by White and
//! by Black. The score is computed from both, by one of the outputs. The number of pieces
//! decides which, so that the network can judge openings and endgames differently. The idea
//! is known as output buckets, and comes from the documentation of the trainer, bullet.
//!
//! A move changes only two to four inputs, so the hidden values are not computed again
//! for each position: they are copied from a similar position and updated. This idea is
//! what makes such networks fast enough (Yu Nasu, "Efficiently Updatable Neural-Network
//! based Evaluation Functions for Computer Shogi", 2018).
//!
//! The areas of the king, or king buckets, are in king_buckets.rs. With them, the board is
//! mirrored if the king is on files e to h. When a king changes area or mirroring, all inputs
//! of its side change. So for each of these cases, the evaluator keeps the last hidden values
//! and updates those: a "Finny table", after Finn Eggers. Both ideas are described on
//! <https://www.chessprogramming.org/NNUE>.
//!
//! The inputs can also tell whether a piece is attacked or defended (piece_states.rs): each
//! state has inputs of its own, so a move then also changes those of pieces that stay.
//!
//! There can also be small layers between the hidden values and the score: see small_layers.rs.

use crate::bitboard::BitBoard;
use crate::king_buckets;
use crate::piece_states::{Attacks, States};
use crate::position::Position;
use crate::types::{Color, Piece, Square};

/// The file with the weights, and what belongs to it.
#[cfg(not(feature = "own-games"))]
#[macro_use]
mod chosen {
    use crate::piece_states::Attacks;
    macro_rules! network_file { () => { "network.bin" }; }
    /// The number of hidden values, for each side. For a network of another size, change
    /// this and replace the file: see training/README.md.
    pub const HIDDEN: usize = 1024;
    /// 1 for a network without king buckets, or `king_buckets::COUNT`.
    pub const BUCKETS: usize = crate::king_buckets::COUNT;
    /// Converts the output to centipawns. Training used 400, but this network then gives
    /// about twice the scores of the first ones, for which the search has its margins.
    pub const SCALE: i64 = 150;
    /// What the inputs tell about attacks, as the network was trained. The size of the file
    /// does not tell `Attacked` and `Hanging` apart.
    pub const ATTACKS: Attacks = Attacks::None;
    /// What follows the hidden values: `Direct`, or for a network trained with `LAYERS`,
    /// `crate::small_layers::Layers<8, 4>` or `Layers<16, 8>`.
    pub type Chosen = crate::small_layers::Layers<8, 4>;
}
#[cfg(feature = "own-games")]
#[macro_use]
mod chosen {
    use crate::piece_states::Attacks;
    macro_rules! network_file { () => { "network-own-games.bin" }; }
    pub const HIDDEN: usize = 512;
    pub const BUCKETS: usize = 1;
    pub const SCALE: i64 = 400;
    pub const ATTACKS: Attacks = Attacks::None;
    pub type Chosen = super::Direct;
}
pub(crate) use chosen::HIDDEN;
use chosen::{ATTACKS, BUCKETS, Chosen, SCALE};

/// Each piece has other weights in each of its states: see piece_states.rs.
const STATES: usize = ATTACKS.states();

/// The file as it is, to tell networks apart.
pub const FILE: &[u8] = include_bytes!(network_file!());

/// So many hidden values are updated at once: with AVX2, they fit in half the registers.
const BLOCK: usize = 128;
const _: () = assert!(HIDDEN % BLOCK == 0, "HIDDEN must be a multiple of BLOCK");
/// One is this number in the hidden values and in the output weights.
pub(crate) const QA: i32 = 255;
pub(crate) const QB: i32 = 64;
/// Each output is for four numbers of pieces: 2 to 5, 6 to 9, and so on. The last one is
/// only for 30 to 32. The trainer has the same rule.
pub(crate) const OUTPUTS: usize = 8;
const PIECES_PER_OUTPUT: usize = 32 / OUTPUTS;
/// Keeps scores away from those that mean mate.
pub(crate) const MAX_SCORE: i64 = 20_000;

pub type Values = [i16; HIDDEN];

/// The part of the file after the hidden values, which computes the score from them.
pub trait Output {
    /// The score for the side to move, before `SCALE`, from the hidden values as seen by it and
    /// by the other side. `output` is the one for the number of pieces.
    fn unscaled_score(&self, us: &Values, them: &Values, output: usize) -> i64;
}

/// The hidden values go straight to the score.
#[repr(C)]
pub struct Direct {
    /// For each output: for the hidden values of the side to move, then of the other side.
    weights: [[Values; 2]; OUTPUTS],
    biases: [i16; OUTPUTS],
}

impl Output for Direct {
    fn unscaled_score(&self, us: &Values, them: &Values, chosen: usize) -> i64 {
        let sum = output(us, them, &self.weights[chosen]);
        // Squaring multiplied by QA twice, so divide by it once here.
        sum / QA as i64 + self.biases[chosen] as i64
    }
}

/// The file from the trainer: whole numbers of 2 bytes, lowest byte first. Small layers also
/// have numbers of 1 and 4 bytes.
#[repr(C, align(64))]
struct Network<const BUCKETS: usize, const STATES: usize, O = Chosen> {
    inputs: [[[Values; 768]; STATES]; BUCKETS],
    biases: Values,
    output: O,
}

#[cfg(target_endian = "big")]
compile_error!("the network is stored with the lowest byte first");

const _: () = assert!(
    FILE.len() == size_of::<Network<BUCKETS, STATES>>(),
    "HIDDEN, BUCKETS, ATTACKS or Chosen in src/network.rs does not fit the size of the network's file, \
     or it does not have 8 outputs",
);

// Safety: every field is made of whole numbers, for which any bytes are valid, and the compiler
// checks that the sizes are equal.
static NETWORK: Network<BUCKETS, STATES> =
    unsafe { std::mem::transmute(*include_bytes!(network_file!())) };

impl<const BUCKETS: usize, const STATES: usize, O: Output> Network<BUCKETS, STATES, O> {
    /// The score for the side to move, before `SCALE`, from the hidden values as seen by
    /// White and by Black.
    fn unscaled_score(&self, [white, black]: &[Values; 2], board: &Position) -> i64 {
        let chosen = output_for(board.occupied().len());
        match board.side_to_move() {
            Color::White => self.output.unscaled_score(white, black, chosen),
            Color::Black => self.output.unscaled_score(black, white, chosen),
        }
    }
}

/// Which output to use with so many pieces on the board, kings and pawns included.
fn output_for(pieces: usize) -> usize {
    (pieces - 2) / PIECES_PER_OUTPUT
}

/// How a side sees the board, and which weights it uses.
#[derive(Clone, Copy, PartialEq)]
struct View {
    bucket: usize,
    /// 7 to mirror the files of all squares, or 0.
    mirror: u16,
}

impl View {
    fn new<const BUCKETS: usize>(board: &Position, side: Color) -> View {
        const { assert!(BUCKETS == 1 || BUCKETS == king_buckets::COUNT, "unknown king buckets") };
        if BUCKETS == 1 {
            return View { bucket: 0, mirror: 0 };
        }
        let king = board.king(side);
        let rank = if side == Color::White { king.rank() } else { 7 - king.rank() };
        let (file, mirror) = if king.file() < 4 { (king.file(), 0) } else { (7 - king.file(), 7) };
        View { bucket: king_buckets::LAYOUT[4 * rank + file], mirror }
    }
}

/// A position, and what its inputs need besides the pieces.
#[derive(Clone)]
struct Scene {
    board: Position,
    states: States,
}

impl Scene {
    const EMPTY: Scene = Scene { board: Position::EMPTY, states: States::EMPTY };

    fn new<const S: usize>(board: &Position, attacks: Attacks) -> Scene {
        let states = if S == 1 { States::EMPTY } else { board.piece_states(attacks) };
        Scene { board: board.clone(), states }
    }

    /// The squares where the inputs differ: there is another piece, or it is in another state.
    fn changed_squares(&self, other: &Scene) -> BitBoard {
        self.board.changed_squares(&other.board) | self.states.changed_squares(other.states)
    }
}

/// The hidden values of a position.
#[derive(Clone)]
#[repr(align(64))]
struct Hidden {
    /// As seen by White and by Black.
    values: [Values; 2],
    scene: Scene,
}

/// The hidden values of a position as seen by one side.
#[derive(Clone)]
#[repr(align(64))]
struct OneSide {
    values: Values,
    scene: Scene,
}

/// The inputs for a piece on a square, as seen by White and by Black, for the first bucket
/// and state, without mirroring. Each sees its own pieces first, and the board from its own side.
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
    fn new<const S: usize>(scene: &Scene, squares: BitBoard) -> Changes {
        let board = &scene.board;
        let mut changes = Changes { list: [[0; 2]; 32], len: 0 };
        for color in [Color::White, Color::Black] {
            for sq in squares & board.colors(color) {
                let piece = board.piece_on(sq).expect("the squares match the bitboards");
                let state = if S == 1 { 0 } else { 768 * scene.states.of(sq) as u16 };
                changes.list[changes.len] = inputs(color, piece, sq).map(|input| state + input);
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
pub struct Evaluator<const B: usize = BUCKETS, const S: usize = STATES, O: 'static = Chosen> {
    network: &'static Network<B, S, O>,
    attacks: Attacks,
    plies: Vec<Hidden>,
    /// The last position of each `View` that was not updated from another ply. With 6 buckets
    /// and 1024 values, about 50 kB.
    kept: Kept,
}

impl Evaluator {
    /// For positions at plies 0 to `max_ply`.
    pub fn new(max_ply: usize) -> Evaluator {
        Evaluator::with_network(&NETWORK, ATTACKS, max_ply)
    }
}

impl<const B: usize, const S: usize, O: Output> Evaluator<B, S, O> {
    fn with_network(network: &'static Network<B, S, O>, attacks: Attacks, max_ply: usize) -> Self {
        assert_eq!(attacks.states(), S);
        let values = network.biases;
        let empty = OneSide { values, scene: Scene::EMPTY };
        Evaluator {
            network,
            attacks,
            plies: vec![Hidden { values: [values; 2], scene: Scene::EMPTY }; max_ply + 1],
            kept: vec![[[empty.clone(), empty.clone()], [empty.clone(), empty]]; B],
        }
    }

    /// The score in centipawns for the side to move. Any `ply` gives the same score, but
    /// it is fastest when the parent of the position was evaluated at `ply - 1`.
    pub fn evaluate(&mut self, board: &Position, ply: usize) -> i32 {
        self.update(board, ply);
        let score = self.network.unscaled_score(&self.plies[ply].values, board);
        let score = score * SCALE / (QA * QB) as i64;
        score.clamp(-MAX_SCORE, MAX_SCORE) as i32
    }

    /// Makes the hidden values at `ply` those of this position.
    fn update(&mut self, board: &Position, ply: usize) {
        if board.changed_squares(&self.plies[ply].scene.board).is_empty() {
            return;
        }
        // Start from the parent. If it was not evaluated, another position is at its ply,
        // and its own parent may be closer.
        let (before, rest) = self.plies.split_at_mut(ply);
        let mut from = None;
        let mut changed = board.occupied();
        for earlier in before.iter().rev().take(2) {
            let squares = board.changed_squares(&earlier.scene.board);
            if squares.len() < changed.len() {
                (from, changed) = (Some(earlier), squares);
            }
            // One move changes at most four squares.
            if changed.len() <= 4 {
                break;
            }
        }
        let Hidden { values: to, scene } = &mut rest[0];
        *scene = Scene::new::<S>(board, self.attacks);
        let sides = [Color::White, Color::Black];
        let Some(from) = from else {
            for side in sides {
                refresh(self.network, &mut self.kept, scene, side, &mut to[side as usize]);
            }
            return;
        };
        let changed = scene.changed_squares(&from.scene);
        let added = Changes::new::<S>(scene, changed);
        let removed = Changes::new::<S>(&from.scene, changed);
        for side in sides {
            let view = View::new::<B>(board, side);
            let to = &mut to[side as usize];
            if view == View::new::<B>(&from.scene.board, side) {
                let weights = self.network.inputs[view.bucket].as_flattened();
                change(&from.values[side as usize], weights, &added, &removed, side, view.mirror, to);
            } else {
                refresh(self.network, &mut self.kept, scene, side, to);
            }
        }
    }
}

/// For each bucket, not mirrored and mirrored, as White and as Black.
type Kept = Vec<[[OneSide; 2]; 2]>;

/// Computes the hidden values of one side when no position on another ply is close or has the
/// same view, from the last position with this view.
fn refresh<const B: usize, const S: usize, O>(
    network: &Network<B, S, O>,
    kept: &mut Kept,
    scene: &Scene,
    side: Color,
    to: &mut Values,
) {
    let board = &scene.board;
    let View { bucket, mirror } = View::new::<B>(board, side);
    let kept = &mut kept[bucket][mirror as usize % 2][side as usize];
    let mut changed = scene.changed_squares(&kept.scene);
    if changed.len() >= board.occupied().len() {
        // Starting from nothing is as fast, and keeps the numbers small.
        *kept = OneSide { values: network.biases, scene: Scene::EMPTY };
        changed = board.occupied();
    }
    let added = Changes::new::<S>(scene, changed);
    let removed = Changes::new::<S>(&kept.scene, changed);
    change(&kept.values, network.inputs[bucket].as_flattened(), &added, &removed, side, mirror, to);
    *kept = OneSide { values: *to, scene: scene.clone() };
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
        weights: &[Values],
        added: &Changes,
        removed: &Changes,
        side: Color,
        mirror: u16,
        to: &mut Values,
    ) {
        let weights = |inputs: &[u16; 2]| &weights[(inputs[side as usize] ^ mirror) as usize];
        // One block after the other, so that the values stay in registers until all pieces
        // are handled. This is much faster for the larger networks.
        for (block, to) in to.as_chunks_mut::<BLOCK>().0.iter_mut().enumerate() {
            let mut values = from.as_chunks::<BLOCK>().0[block];
            for inputs in added.as_slice() {
                let weights = weights(inputs).as_chunks::<BLOCK>().0[block];
                for i in 0..BLOCK {
                    values[i] += weights[i];
                }
            }
            for inputs in removed.as_slice() {
                let weights = weights(inputs).as_chunks::<BLOCK>().0[block];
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
pub(crate) mod tests {
    use super::*;
    use crate::small_layers::{self, Layers};

    /// The unscaled score, computed from the definition, without shortcuts.
    pub(crate) trait Definition: Output {
        /// Of the side to move, then of the other side.
        fn slow_score(&self, values: &[Vec<i64>; 2], output: usize) -> i64;

        /// Panics if the weights can make a number too large.
        fn check_range(&self);
    }

    impl Definition for Direct {
        fn slow_score(&self, values: &[Vec<i64>; 2], output: usize) -> i64 {
            let values = values.iter().flatten().zip(self.weights[output].as_flattened());
            let sum: i64 = values.map(|(value, &weight)| (*value).clamp(0, 255).pow(2) * weight as i64).sum();
            sum / 255 + self.biases[output] as i64
        }

        fn check_range(&self) {
            // The output weights allow the short multiplication in `output`.
            for weights in self.weights.as_flattened() {
                assert!(weights.iter().all(|w| (-127..=127).contains(w)));
                // The sum is largest if the values are QA where the weight is positive and 0
                // elsewhere, and smallest the other way around. Any part of it is in between.
                for sign in [1, -1] {
                    let total: i64 = weights.iter().map(|&w| (sign * w as i64).max(0)).sum();
                    assert!(total * (QA * QA) as i64 <= i32::MAX as i64);
                }
            }
        }
    }

    /// The score, computed from the definition, without updates or shortcuts.
    fn slow_score<const B: usize, const S: usize, O: Definition>(
        network: &Network<B, S, O>,
        attacks: Attacks,
        board: &Position,
    ) -> i32 {
        let us = board.side_to_move();
        // The last number of pieces for each output but the last.
        let output = [5, 9, 13, 17, 21, 25, 29].iter().filter(|&&n| board.occupied().len() > n).count();
        let values = [us, !us].map(|side| {
            let turned = |sq: Square| if side == Color::White { sq.index() } else { sq.index() ^ 56 };
            let king = turned(board.king(side));
            let mirrored = B > 1 && king % 8 > 3;
            let seen = |sq: usize| if mirrored { sq / 8 * 8 + 7 - sq % 8 } else { sq };
            let bucket = if B > 1 { king_buckets::LAYOUT[seen(king) / 8 * 4 + seen(king) % 8] } else { 0 };
            let active = board.occupied().map(|sq| {
                let piece = board.piece_on(sq).unwrap() as usize;
                let color = board.color_on(sq).unwrap();
                let by = |color| !(board.attackers(sq, board.occupied()) & board.colors(color)).is_empty();
                let state = match attacks {
                    Attacks::None => 0,
                    Attacks::Attacked => by(!color) as usize,
                    Attacks::Hanging => (by(!color) && !by(color)) as usize,
                    Attacks::Both => 2 * by(!color) as usize + by(color) as usize,
                };
                &network.inputs[bucket][state][384 * (color != side) as usize + 64 * piece + seen(turned(sq))]
            });
            let active: Vec<&Values> = active.collect();
            (0..HIDDEN).map(|i| network.biases[i] as i64 + active.iter().map(|w| w[i] as i64).sum::<i64>()).collect()
        });
        (network.output.slow_score(&values, output) * SCALE / (255 * 64)).clamp(-MAX_SCORE, MAX_SCORE) as i32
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
            assert_eq!(evaluator.evaluate(&board, 0), slow_score(&NETWORK, ATTACKS, &board), "{board}");
            for mv in board.legal_moves() {
                let mut next = board.clone();
                next.play(mv);
                assert_eq!(evaluator.evaluate(&next, 1), slow_score(&NETWORK, ATTACKS, &next), "{board} {mv}");
            }
        }
    }

    /// Plays random games on several plies, as a search does: with null moves, going back to
    /// earlier plies, and leaving some positions out.
    fn follow_random_games<const B: usize, const S: usize, O: Definition>(
        network: &'static Network<B, S, O>,
        attacks: Attacks,
    ) {
        const PLIES: usize = 30;
        let mut evaluator = Evaluator::with_network(network, attacks, PLIES);
        let mut random = 1u64;
        let mut random = |below: usize| {
            // SplitMix64
            random = random.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = (random ^ (random >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            (z ^ (z >> 31)) as usize % below
        };
        let [mut castled, mut crossed, mut promoted, mut en_passant, mut passed] = [0; 5];
        for fen in [
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
            "4k3/P5PP/8/2p2p2/3P2P1/8/pp5p/4K3 b - - 0 1",
            "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
        ] {
            let mut path: Vec<Position> = vec![fen.parse().unwrap()];
            for _ in 0..700 {
                let mut next = path.last().unwrap().clone();
                let moves = next.legal_moves();
                if moves.is_empty() || path.len() > PLIES || random(10) == 0 {
                    path.truncate(1 + random(path.len()));
                    continue;
                }
                if let Some(same) = next.null_move().filter(|_| random(10) == 0) {
                    next = same;
                    passed += 1;
                } else {
                    // En passant is rare, so always play it.
                    let capture = moves.iter().find(|&&mv| next.is_en_passant(mv));
                    let mv = *capture.unwrap_or(&moves[random(moves.len())]);
                    if next.piece_on(mv.from) == Some(Piece::King) {
                        castled += (mv.from.file().abs_diff(mv.to.file()) == 2) as u32;
                        crossed += ((mv.from.file() < 4) != (mv.to.file() < 4)) as u32;
                    }
                    promoted += mv.promotion.is_some() as u32;
                    en_passant += next.is_en_passant(mv) as u32;
                    next.play(mv);
                }
                if random(5) > 0 {
                    assert_eq!(evaluator.evaluate(&next, path.len()), slow_score(network, attacks, &next), "{next}");
                }
                path.push(next);
            }
        }
        let events = [castled, crossed, promoted, en_passant, passed];
        assert!(events.iter().all(|&n| n >= 3), "too few of some moves: {events:?}");
    }

    #[test]
    fn scores_match_the_definition_in_random_games() {
        follow_random_games(&NETWORK, ATTACKS);
        follow_random_games(made_up::<{ king_buckets::COUNT }, 1>(), Attacks::None);
        follow_random_games(made_up::<{ king_buckets::COUNT }, 2>(), Attacks::Attacked);
        follow_random_games(made_up::<{ king_buckets::COUNT }, 2>(), Attacks::Hanging);
        follow_random_games(made_up::<{ king_buckets::COUNT }, 4>(), Attacks::Both);
        follow_random_games(made_up::<1, 4>(), Attacks::Both);
        follow_random_games(made_up_layers::<{ king_buckets::COUNT }, 1, 8, 4>(), Attacks::None);
        follow_random_games(made_up_layers::<{ king_buckets::COUNT }, 4, 16, 8>(), Attacks::Both);
    }

    #[test]
    fn mirrored_positions_have_the_same_score() {
        let mut evaluator = Evaluator::with_network(made_up::<{ king_buckets::COUNT }, 4>(), Attacks::Both, 0);
        for board in puzzles() {
            let fen = board.to_string();
            let mut fields = fen.split(' ');
            let (pieces, side) = (fields.next().unwrap(), fields.next().unwrap());
            let ranks: Vec<String> = pieces.split('/').map(|rank| rank.chars().rev().collect()).collect();
            let mut score = |pieces: &str| {
                let board = format!("{pieces} {side} - - 0 1").parse().unwrap();
                evaluator.evaluate(&board, 0)
            };
            assert_eq!(score(pieces), score(&ranks.join("/")), "{fen}");
        }
    }

    #[test]
    fn king_buckets_have_no_gaps() {
        for bucket in 0..king_buckets::COUNT {
            assert!(king_buckets::LAYOUT.contains(&bucket), "{bucket}");
        }
    }

    /// Computed from the trainer's file by a separate program.
    #[test]
    fn known_scores() {
        for (fen, normal, own_games) in [
            ("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", 26, 42),
            ("rnb1kbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", 458, 1077),
            ("rnb1kbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 1", -392, -867),
            ("r4rk1/pp3ppp/2n5/3p4/3P4/2N5/PP3PPP/R4RK1 w - - 0 1", 27, 24),
            ("4k3/pp3p2/4r3/8/8/4R3/PP3P2/4K1N1 b - - 0 1", -634, -432),
            ("4k3/8/8/8/8/8/4P3/4K3 w - - 0 1", 53, 510),
            ("2k4r/ppp5/8/8/8/8/1K3PPP/R7 w - - 0 1", 23, 6),
            ("8/5k2/3p4/8/3K4/4P3/8/8 b - - 0 1", 1, -191),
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

    /// A made-up network whose buckets, states and outputs differ, in the order of the file. The
    /// trainer's function with this name makes the same one. Only the first 128 hidden values
    /// are used, so the scores do not depend on `HIDDEN`.
    fn made_up<const B: usize, const S: usize>() -> &'static Network<B, S, Direct> {
        let row = |weight: &dyn Fn(usize) -> usize, middle: i16| -> Values {
            std::array::from_fn(|i| if i < 128 { weight(i) as i16 - middle } else { 0 })
        };
        let mut file = Vec::new();
        for input in 0..768 * S * B {
            file.extend(row(&|i| (input * 7 + i * 13) % 61, 30));
        }
        file.extend(row(&|i| i * 5 % 101, 0));
        for output in 0..8 {
            for side in 0..2 {
                file.extend(row(&|i| (output * 37 + side * 53 + i * 29) % 127, 63));
            }
        }
        file.extend((0..8).map(|output| 1000 * output - 3000));

        leak(file.iter().flat_map(|number| number.to_le_bytes()).collect())
    }

    /// The same with small layers. In each side, only the first 64 hidden values of both halves
    /// are used, so only 128 inputs of the first layer are not zero.
    fn made_up_layers<const B: usize, const S: usize, const FIRST: usize, const PAIRS: usize>()
    -> &'static Network<B, S, Layers<FIRST, PAIRS>> {
        let half = HIDDEN / 2;
        let row = |weight: &dyn Fn(usize) -> usize, middle: i16| -> Values {
            std::array::from_fn(|i| if i % half < 64 { weight(i / half * 64 + i % half) as i16 - middle } else { 0 })
        };
        let mut file = Vec::new();
        for input in 0..768 * S * B {
            file.extend(row(&|i| (input * 7 + i * 13) % 61, 30));
        }
        file.extend(row(&|i| i * 5 % 101, 0));
        let mut file: Vec<u8> = file.iter().flat_map(|number| number.to_le_bytes()).collect();
        file.extend(small_layers::tests::made_up_file::<FIRST>());
        leak(file)
    }

    /// The network in a file, for the rest of the program.
    fn leak<const B: usize, const S: usize, O: Output>(mut file: Vec<u8>) -> &'static Network<B, S, O> {
        #[repr(align(64))]
        struct Line(#[allow(dead_code)] [u8; 64]);
        file.resize(file.len().next_multiple_of(64), 0);
        let lines: Vec<Line> = file.as_chunks().0.iter().map(|line| Line(*line)).collect();
        assert_eq!(size_of_val(&lines[..]), size_of::<Network<B, S, O>>());
        // Safety: the size and alignment are right, any numbers are valid, and it is never freed.
        unsafe { &*lines.leak().as_ptr().cast::<Network<B, S, O>>() }
    }

    /// The trainer's test with this name has the same scores.
    #[test]
    fn made_up_network() {
        const SEVERAL: usize = king_buckets::COUNT;
        fn check<const B: usize, const S: usize>(attacks: Attacks, fen: &str, score: i64) {
            let board = fen.parse().unwrap();
            let mut evaluator = Evaluator::with_network(made_up::<B, S>(), attacks, 0);
            evaluator.update(&board, 0);
            let values = &evaluator.plies[0].values;
            assert_eq!(evaluator.network.unscaled_score(values, &board), score, "{attacks:?}, {B} buckets: {fen}");
        }
        // For each kind of `Attacks`, without and with king buckets.
        for (fen, one, several) in [
            ("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", [-5575, -5575, -5575, 15631], [26247, 15538, 15538, 10417]),
            ("r1bqkb1r/pppp1ppp/2n5/8/4n3/5N2/PPP2PPP/RNBQKB1R w KQkq - 0 1", [4673, 6914, 4673, 10135], [-8874, -5538, -3918, 1353]),
            ("r1bq1rk1/ppp2ppp/8/3p4/3P4/8/PPP2PPP/R1BQ1RK1 b - - 0 1", [11500, 11500, 11500, -14473], [7547, 7547, 7547, -26007]),
            ("r4rk1/pp3ppp/2n5/3p4/3P4/2N5/PP3PPP/R4RK1 w - - 0 1", [-10795, -14959, -14959, 13091], [1878, 4197, 4197, 24500]),
            ("4r1k1/pp3ppp/8/3p4/3P4/8/PP3PPP/4R1K1 b - - 0 1", [23837, 25502, 25502, 8014], [6263, 7053, 7053, -6986]),
            ("4k3/pp3p2/4r3/8/8/4R3/PP3P2/4K1N1 b - - 0 1", [-9466, -1907, -9466, -12421], [2602, -9662, -6620, 12459]),
            ("4k3/p4r2/8/8/8/8/P4R2/4K3 w - - 0 1", [6317, 538, 6317, 1186], [2317, 3813, -1507, 6674]),
            ("4k3/8/8/8/8/8/4P3/4K3 b - - 0 1", [1106, 1106, 1106, -630], [-6047, 2950, 2950, -5547]),
            ("2k4r/ppp5/8/8/8/8/1K3PPP/R7 w - - 0 1", [-14842, 817, 817, 20281], [1122, -9428, -9428, -3960]),
            ("8/5k2/3p4/8/3K4/4P3/8/8 b - - 0 1", [1526, 1526, 1526, -2344], [-4480, -2005, -2005, -10682]),
        ] {
            check::<1, 1>(Attacks::None, fen, one[0]);
            check::<1, 2>(Attacks::Attacked, fen, one[1]);
            check::<1, 2>(Attacks::Hanging, fen, one[2]);
            check::<1, 4>(Attacks::Both, fen, one[3]);
            check::<SEVERAL, 1>(Attacks::None, fen, several[0]);
            check::<SEVERAL, 2>(Attacks::Attacked, fen, several[1]);
            check::<SEVERAL, 2>(Attacks::Hanging, fen, several[2]);
            check::<SEVERAL, 4>(Attacks::Both, fen, several[3]);
        }
    }

    /// The trainer's test with this name has the same scores.
    #[test]
    fn made_up_network_with_layers() {
        fn check<const S: usize, const FIRST: usize, const PAIRS: usize>(attacks: Attacks, scores: [i64; 10]) {
            let fens = [
                "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
                "r1bqkb1r/pppp1ppp/2n5/8/4n3/5N2/PPP2PPP/RNBQKB1R w KQkq - 0 1",
                "r1bq1rk1/ppp2ppp/8/3p4/3P4/8/PPP2PPP/R1BQ1RK1 b - - 0 1",
                "r4rk1/pp3ppp/2n5/3p4/3P4/2N5/PP3PPP/R4RK1 w - - 0 1",
                "4r1k1/pp3ppp/8/3p4/3P4/8/PP3PPP/4R1K1 b - - 0 1",
                "4k3/pp3p2/4r3/8/8/4R3/PP3P2/4K1N1 b - - 0 1",
                "4k3/p4r2/8/8/8/8/P4R2/4K3 w - - 0 1",
                "4k3/8/8/8/8/8/4P3/4K3 b - - 0 1",
                "2k4r/ppp5/8/8/8/8/1K3PPP/R7 w - - 0 1",
                "8/5k2/3p4/8/3K4/4P3/8/8 b - - 0 1",
            ];
            let network = made_up_layers::<{ king_buckets::COUNT }, S, FIRST, PAIRS>();
            let mut evaluator = Evaluator::with_network(network, attacks, 0);
            let found = fens.map(|fen| {
                let board = fen.parse().unwrap();
                evaluator.update(&board, 0);
                network.unscaled_score(&evaluator.plies[0].values, &board)
            });
            assert_eq!(found, scores, "{attacks:?}, {FIRST}");
        }
        check::<1, 8, 4>(Attacks::None, [-11767, 1895, 12666, 12226, -9299, -17384, 11106, -5562, -22049, -491]);
        check::<1, 16, 8>(Attacks::None, [-18047, 9199, -7642, 18818, -8361, -25233, 16095, -27465, 17487, -17580]);
        check::<4, 8, 4>(Attacks::Both, [-1759, -29468, -1724, 7823, -6363, -8511, 19185, -5459, -13489, -14665]);
        check::<4, 16, 8>(Attacks::Both, [-8244, -31127, -9147, 29188, -9891, 8741, 17244, -21684, 13326, -34196]);
    }

    #[test]
    fn plain_and_avx2_give_the_same_output() {
        // Any weights will do, so also if the chosen network has small layers.
        let weights = &made_up::<1, 1>().output.weights;
        let mut evaluator = Evaluator::new(0);
        for board in puzzles() {
            evaluator.evaluate(&board, 0);
            let [white, black] = &evaluator.plies[0].values;
            for weights in weights {
                assert_eq!(output(white, black, weights), output_plain(white, black, weights), "{board}");
            }
        }
        for value in [i16::MIN, -1, 0, 1, 254, 255, 256, i16::MAX] {
            let values = std::array::from_fn(|i| if i % 3 == 0 { 255 } else { value });
            for weights in weights {
                assert_eq!(output(&values, &values, weights), output_plain(&values, &values, weights), "{value}");
            }
        }
    }

    #[test]
    fn numbers_stay_in_range() {
        NETWORK.output.check_range();
        // No 32 pieces can make a hidden value too large for an i16, also when up to 31
        // others are added before they are removed.
        for i in 0..HIDDEN {
            let largest = NETWORK.inputs.as_flattened().as_flattened().iter().map(|w| (w[i] as i32).abs()).max().unwrap();
            assert!(63 * largest + (NETWORK.biases[i] as i32).abs() <= i16::MAX as i32);
        }
    }
}
