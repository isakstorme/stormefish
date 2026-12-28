//! Reads a finished network and measures its error, with the whole-number
//! arithmetic the engine will use.

use std::fs;
use std::io;

use bullet::game::outputs::OutputBuckets;
use bulletformat::{BulletFormat, ChessBoard};

use crate::{ChooseOutput, OUTPUTS, QA, QB, RESULT_SHARE, SCALE, data};

/// Positions to measure, at most, from each set.
const SAMPLE: usize = 1_000_000;

/// Positions whose scores are compared with those of the engine.
const KNOWN: [&str; 6] = [
    "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
    "rnb1kbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
    "rnb1kbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 1",
    "r4rk1/pp3ppp/2n5/3p4/3P4/2N5/PP3PPP/R4RK1 w - - 0 1",
    "4k3/pp3p2/4r3/8/8/4R3/PP3P2/4K1N1 b - - 0 1",
    "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1",
];

/// quantised.bin: whole numbers of 2 bytes, lowest first. `hidden` weights for each
/// of the 768 inputs, `hidden` biases, 2 * `hidden` weights for each output, and a bias for
/// each output. There are 8 outputs, or only one in the older networks.
pub struct Network {
    hidden: usize,
    outputs: usize,
    pub values: Vec<i16>,
}

impl Network {
    fn read(file: &str) -> io::Result<Network> {
        Network::parse(&fs::read(file)?).ok_or_else(|| io::Error::other(format!("{file}: not a network")))
    }

    /// The size of the file tells the number of hidden neurons and of outputs.
    pub fn parse(bytes: &[u8]) -> Option<Network> {
        [OUTPUTS, 1].into_iter().find_map(|outputs| {
            let hidden = (bytes.len() / 2).checked_sub(outputs)? / (769 + 2 * outputs);
            let size = (769 + 2 * outputs) * hidden + outputs;
            // bullet fills the file up to a multiple of 64 bytes. The engine needs a multiple
            // of 128 hidden neurons, for which no real file fits both numbers of outputs.
            if hidden == 0 || hidden % 128 != 0 || bytes.len() != (2 * size).next_multiple_of(64) {
                return None;
            }
            let values = bytes.as_chunks::<2>().0[..size].iter().map(|b| i16::from_le_bytes(*b)).collect();
            Some(Network { hidden, outputs, values })
        })
    }

    fn to_bytes(&self) -> Vec<u8> {
        let mut bytes: Vec<u8> = self.values.iter().flat_map(|value| value.to_le_bytes()).collect();
        bytes.resize(bytes.len().next_multiple_of(64), 0);
        bytes
    }

    /// The same network with 8 equal outputs. None if it has more than one already.
    fn with_copied_output(&self) -> Option<Network> {
        if self.outputs != 1 {
            return None;
        }
        let (before, output) = self.values.split_at(769 * self.hidden);
        let (weights, bias) = output.split_at(2 * self.hidden);
        let values = [before, &weights.repeat(OUTPUTS), &bias.repeat(OUTPUTS)].concat();
        Some(Network { hidden: self.hidden, outputs: OUTPUTS, values })
    }

    /// The score for the side to move, on the scale of the training.
    fn score(&self, board: &ChessBoard) -> i32 {
        self.scaled_score(board, SCALE)
    }

    /// The score for the side to move, if the engine has this `SCALE`.
    fn scaled_score(&self, board: &ChessBoard, scale: i32) -> i32 {
        (self.unscaled_score(board) as i64 * scale as i64 / (QA as i64 * QB as i64)) as i32
    }

    pub fn unscaled_score(&self, board: &ChessBoard) -> i32 {
        let chosen = if self.outputs == 1 { 0 } else { ChooseOutput::default().bucket(board) as usize };
        let (inputs, rest) = self.values.split_at(768 * self.hidden);
        let (biases, rest) = rest.split_at(self.hidden);
        let (weights, output_biases) = rest.split_at(2 * self.hidden * self.outputs);
        let weights = &weights[2 * self.hidden * chosen..][..2 * self.hidden];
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
        (sum / QA as i64) as i32 + output_biases[chosen] as i32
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
        let (hidden, outputs) = (network.hidden, network.outputs);
        println!("  {:.5}  {:.5}  {file} ({hidden} hidden neurons, outputs: {outputs})", error(&train, |b| network.score(b)), error(&test, |b| network.score(b)));
    }
    Ok(())
}

/// Prints the scores that the test `known_scores` in the engine's src/network.rs expects, if its
/// `SCALE` is this one.
pub fn scores(file: &str, scale: i32) -> io::Result<()> {
    let network = Network::read(file)?;
    println!("Scores of {file} ({} hidden neurons, outputs: {}), scale {scale}:", network.hidden, network.outputs);
    for fen in KNOWN {
        println!("            (\"{fen}\", {}),", network.scaled_score(&format!("{fen} | 0 | 0.5").parse().unwrap(), scale));
    }
    Ok(())
}

/// Writes a network with one output as one with 8 equal outputs, which gives the same scores.
/// The engine reads only networks with 8.
pub fn copy_output(old: &str, new: &str) -> io::Result<()> {
    let network = Network::read(old)?
        .with_copied_output()
        .ok_or_else(|| io::Error::other(format!("{old} has {OUTPUTS} outputs already")))?;
    fs::write(new, network.to_bytes())
}

/// The numbers of a made-up network whose 8 outputs differ. The engine's test `made_up_network`
/// has the same network and scores.
#[cfg(test)]
pub fn made_up(hidden: usize) -> Vec<i16> {
    let row = |weight: &dyn Fn(usize) -> usize, middle: i16| -> Vec<i16> {
        (0..hidden).map(|i| if i < 128 { weight(i) as i16 - middle } else { 0 }).collect()
    };
    let mut values = Vec::new();
    for input in 0..768 {
        values.extend(row(&|i| (input * 7 + i * 13) % 61, 30));
    }
    values.extend(row(&|i| i * 5 % 101, 0));
    for output in 0..OUTPUTS {
        for side in 0..2 {
            values.extend(row(&|i| (output * 37 + side * 53 + i * 29) % 127, 63));
        }
    }
    values.extend((0..OUTPUTS as i16).map(|output| 1000 * output - 3000));
    values
}

/// Its scores before they are scaled, for positions that use different outputs.
#[cfg(test)]
pub const MADE_UP_SCORES: [(&str, i32); 8] = [
    ("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", -5575),
    ("r1bqkb1r/pppp1ppp/2n5/8/4n3/5N2/PPP2PPP/RNBQKB1R w KQkq - 0 1", 4673),
    ("r1bq1rk1/ppp2ppp/8/3p4/3P4/8/PPP2PPP/R1BQ1RK1 b - - 0 1", 11500),
    ("r4rk1/pp3ppp/2n5/3p4/3P4/2N5/PP3PPP/R4RK1 w - - 0 1", -10795),
    ("4r1k1/pp3ppp/8/3p4/3P4/8/PP3PPP/4R1K1 b - - 0 1", 23837),
    ("4k3/pp3p2/4r3/8/8/4R3/PP3P2/4K1N1 b - - 0 1", -9466),
    ("4k3/p4r2/8/8/8/8/P4R2/4K3 w - - 0 1", 6317),
    ("4k3/8/8/8/8/8/4P3/4K3 b - - 0 1", 1106),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn board(fen: &str) -> ChessBoard {
        format!("{fen} | 0 | 0.5").parse().unwrap()
    }

    #[test]
    fn the_number_of_pieces_chooses_the_output() {
        for (output, pieces) in [2..=5, 6..=9, 10..=13, 14..=17, 18..=21, 22..=25, 26..=29, 30..=32]
            .into_iter()
            .enumerate()
        {
            for pieces in pieces {
                // Only the number of pieces matters here.
                let board = ChessBoard { occ: u64::MAX >> (64 - pieces), ..board(KNOWN[0]) };
                assert_eq!(ChooseOutput::default().bucket(&board) as usize, output, "{pieces}");
            }
        }
    }

    #[test]
    fn made_up_network() {
        for hidden in [128, 256, 512] {
            let network = Network { hidden, outputs: OUTPUTS, values: made_up(hidden) };
            let network = Network::parse(&network.to_bytes()).unwrap();
            assert_eq!((network.hidden, network.outputs), (hidden, OUTPUTS));
            assert!(network.with_copied_output().is_none());
            for (fen, score) in MADE_UP_SCORES {
                assert_eq!(network.unscaled_score(&board(fen)), score, "{fen}");
            }
        }
    }

    #[test]
    fn copied_outputs_give_the_same_scores() {
        for hidden in [128, 256, 512] {
            let mut values = made_up(hidden);
            values.truncate(771 * hidden + 1);
            let old = Network { hidden, outputs: 1, values };
            let old = Network::parse(&old.to_bytes()).unwrap();
            assert_eq!((old.hidden, old.outputs), (hidden, 1));
            let new = Network::parse(&old.with_copied_output().unwrap().to_bytes()).unwrap();
            assert_eq!((new.hidden, new.outputs), (hidden, OUTPUTS));
            for (fen, _) in MADE_UP_SCORES {
                assert_eq!(new.unscaled_score(&board(fen)), old.unscaled_score(&board(fen)), "{fen}");
            }
        }
    }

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
