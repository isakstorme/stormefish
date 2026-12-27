//! Reads a finished network and measures its error, with the whole-number
//! arithmetic the engine will use.

use std::fs;
use std::io;

use bulletformat::{BulletFormat, ChessBoard};

use crate::{QA, QB, RESULT_SHARE, SCALE, data};

/// Positions to measure, at most, from each set.
const SAMPLE: usize = 1_000_000;

/// Positions whose scores are compared with those of the engine.
const KNOWN: [&str; 4] = [
    "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
    "rnb1kbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
    "rnb1kbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 1",
    "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1",
];

/// quantised.bin: whole numbers of 2 bytes, lowest first. `hidden` weights for each
/// of the 768 inputs, `hidden` biases, 2 * `hidden` output weights, the output bias.
struct Network {
    hidden: usize,
    values: Vec<i16>,
}

impl Network {
    fn read(file: &str) -> io::Result<Network> {
        Network::parse(&fs::read(file)?).ok_or_else(|| io::Error::other(format!("{file}: not a network")))
    }

    /// The size of the file tells the number of hidden neurons.
    fn parse(bytes: &[u8]) -> Option<Network> {
        let hidden = (bytes.len() / 2).checked_sub(1)? / 771;
        let size = 771 * hidden + 1;
        // bullet fills the file up to a multiple of 64 bytes.
        if hidden == 0 || bytes.len() != (2 * size).next_multiple_of(64) {
            return None;
        }
        let values = bytes.as_chunks::<2>().0[..size].iter().map(|b| i16::from_le_bytes(*b)).collect();
        Some(Network { hidden, values })
    }

    /// The score for the side to move, on the scale of the training.
    fn score(&self, board: &ChessBoard) -> i32 {
        self.scaled_score(board, SCALE)
    }

    /// The score for the side to move, if the engine has this `SCALE`.
    fn scaled_score(&self, board: &ChessBoard, scale: i32) -> i32 {
        let (inputs, rest) = self.values.split_at(768 * self.hidden);
        let (biases, rest) = rest.split_at(self.hidden);
        let (weights, bias) = rest.split_at(2 * self.hidden);
        let mut hidden = [biases.to_vec(), biases.to_vec()];
        for (piece, square) in *board {
            let (theirs, kind, square) = ((piece >> 3) as usize, (piece & 7) as usize, square as usize);
            for (side, values) in hidden.iter_mut().enumerate() {
                let turned = if side == 0 { square } else { square ^ 56 };
                let input = 384 * (theirs ^ side) + 64 * kind + turned;
                for (value, weight) in values.iter_mut().zip(&inputs[input * self.hidden..]) {
                    *value += weight;
                }
            }
        }
        let sum: i64 = hidden.iter().flatten().zip(weights).map(|(&value, &weight)| {
            let value = value.clamp(0, QA) as i64;
            value * value * weight as i64
        }).sum();
        let output = sum / QA as i64 + bias[0] as i64;
        (output * scale as i64 / (QA as i64 * QB as i64)) as i32
    }
}

fn expected(score: f32) -> f32 {
    1.0 / (1.0 + (-score / SCALE as f32).exp())
}

/// The mean squared error, as in training.
fn error(boards: &[ChessBoard], score: impl Fn(&ChessBoard) -> i32) -> f64 {
    let sum: f64 = boards.iter().map(|board| {
        let target = RESULT_SHARE * board.result() + (1.0 - RESULT_SHARE) * expected(board.score() as f32);
        ((expected(score(board) as f32) - target) as f64).powi(2)
    }).sum();
    sum / boards.len().max(1) as f64
}

fn sample(file: &str) -> io::Result<Vec<ChessBoard>> {
    let mut bytes = Vec::new();
    io::Read::read_to_end(&mut io::Read::take(fs::File::open(file)?, 32 * SAMPLE as u64), &mut bytes)?;
    Ok(bytes.as_chunks::<32>().0.iter().map(|b| ChessBoard {
        occ: u64::from_le_bytes(b[..8].try_into().unwrap()),
        pcs: b[8..24].try_into().unwrap(),
        score: i16::from_le_bytes([b[24], b[25]]),
        result: b[26],
        ksq: b[27],
        opp_ksq: b[28],
        extra: b[29..].try_into().unwrap(),
    }).collect())
}

pub fn evaluate(folder: &str, networks: &[&str]) -> io::Result<()> {
    let (train, test) = (sample(&data::train_file(folder))?, sample(&data::test_file(folder))?);
    println!("Error on {} positions trained on, and {} from other games:", train.len(), test.len());
    println!("  {:.5}  {:.5}  always equal", error(&train, |_| 0), error(&test, |_| 0));
    for file in networks {
        let network = Network::read(file)?;
        let hidden = network.hidden;
        println!("  {:.5}  {:.5}  {file} ({hidden} hidden neurons)", error(&train, |b| network.score(b)), error(&test, |b| network.score(b)));
    }
    Ok(())
}

/// Prints the scores that the test `known_scores` in the engine's src/network.rs expects, if its
/// `SCALE` is this one.
pub fn scores(file: &str, scale: i32) -> io::Result<()> {
    let network = Network::read(file)?;
    println!("Scores of {file} ({} hidden neurons), scale {scale}:", network.hidden);
    for fen in KNOWN {
        println!("            (\"{fen}\", {}),", network.scaled_score(&format!("{fen} | 0 | 0.5").parse().unwrap(), scale));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pawn_counts_for_its_owner() {
        for hidden in [128, 256, 512] {
            pawn_counts_for_its_owner(hidden);
        }
    }

    fn pawn_counts_for_its_owner(hidden: usize) {
        // One neuron for own pawns and one for the other side's.
        let mut values = vec![0i16; 771 * hidden + 1];
        for square in 0..64 {
            values[square * hidden] = 30;
            values[(384 + square) * hidden + 1] = 30;
        }
        values[769 * hidden] = 640;
        values[769 * hidden + 1] = -640;
        let mut bytes: Vec<u8> = values.iter().flat_map(|value| value.to_le_bytes()).collect();
        assert!(Network::parse(&bytes).is_none());
        bytes.resize(bytes.len().next_multiple_of(64), 0);
        let network = Network::parse(&bytes).unwrap();
        assert_eq!(network.hidden, hidden);
        let score = |fen: &str| network.score(&format!("{fen} | 0 | 0.5").parse().unwrap());
        let white = score("4k3/8/8/8/8/8/PP6/4K3 w - - 0 1");
        // 60 * 60 * 640 / 255 * 400 / (255 * 64)
        assert_eq!(white, 221);
        assert_eq!(score("4k3/8/8/8/8/8/PP6/4K3 b - - 0 1"), -white);
        assert_eq!(score("4k3/pp6/8/8/8/8/8/4K3 b - - 0 1"), white);
        assert_eq!(score("4k3/pp6/8/8/8/8/PP6/4K3 w - - 0 1"), 0);
    }
}
