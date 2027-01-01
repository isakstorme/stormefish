//! Reads a finished network and measures its error, with the whole-number
//! arithmetic the engine will use.

use std::fs;
use std::io;

use bullet::game::{inputs::SparseInputType, outputs::OutputBuckets};
use bulletformat::{BulletFormat, ChessBoard};

use crate::inputs::{self, Attacks, Inputs};
use crate::layers::{self, Active, Layers};
use crate::{ChooseOutput, OUTPUTS, QA, QB, RESULT_SHARE, SCALE, data};

/// Positions to measure, at most, from each set.
const SAMPLE: usize = 1_000_000;

/// Positions whose scores are compared with those of the engine.
const KNOWN: [&str; 8] = [
    "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
    "rnb1kbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
    "rnb1kbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 1",
    "r4rk1/pp3ppp/2n5/3p4/3P4/2N5/PP3PPP/R4RK1 w - - 0 1",
    "4k3/pp3p2/4r3/8/8/4R3/PP3P2/4K1N1 b - - 0 1",
    "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1",
    // With those above, the kings are in all areas of src/king_buckets.rs.
    "2k4r/ppp5/8/8/8/8/1K3PPP/R7 w - - 0 1",
    "8/5k2/3p4/8/3K4/4P3/8/8 b - - 0 1",
];

/// quantised.bin: whole numbers of 2 bytes, lowest first. `hidden` weights for each
/// of the 768 inputs of each state of a piece, for each king bucket, `hidden` biases, 2 * `hidden` weights for each
/// output, and a bias for each output. There are 8 outputs, or only one in the older networks.
/// With small layers, those are after the hidden biases instead: see layers.rs.
pub struct Network {
    inputs: Inputs,
    hidden: usize,
    outputs: usize,
    /// Everything but the small layers.
    pub values: Vec<i16>,
    layers: Option<Layers>,
}

impl Network {
    fn read(file: &str, attacks: Attacks) -> io::Result<Network> {
        Network::parse(&fs::read(file)?, attacks)
            .ok_or_else(|| io::Error::other(format!("{file}: not a network with attacks: {attacks:?}")))
    }

    /// The size of the file tells the number of king buckets, hidden neurons and outputs, and
    /// the small layers. It does not tell `Attacked` and `Hanging` apart, so `attacks` must be given.
    pub fn parse(bytes: &[u8], attacks: Attacks) -> Option<Network> {
        Network::parse_direct(bytes, attacks).or_else(|| Network::parse_layers(bytes, attacks))
    }

    fn parse_layers(bytes: &[u8], attacks: Attacks) -> Option<Network> {
        let sizes = [1, inputs::COUNT].into_iter().flat_map(|buckets| layers::SIZES.map(|first| (buckets, first)));
        sizes.into_iter().find_map(|(buckets, first)| {
            let for_each_hidden = 768 * buckets * attacks.states() + 1;
            // The file grows by the same number of bytes for each 128 hidden neurons.
            let without_hidden = layers::file_size(0, first);
            let for_128 = 128 * 2 * for_each_hidden + layers::file_size(128, first) - without_hidden;
            let hidden = 128 * (bytes.len().checked_sub(without_hidden)? / for_128);
            let (before, all) = (2 * for_each_hidden * hidden, for_128 * hidden / 128 + without_hidden);
            if hidden == 0 || bytes.len() != all.next_multiple_of(64) {
                return None;
            }
            let values = bytes[..before].as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
            let layers = Some(Layers::parse(&bytes[before..all], hidden, first));
            Some(Network { inputs: Inputs::new(buckets, attacks), hidden, outputs: OUTPUTS, values, layers })
        })
    }

    /// Networks without small layers.
    fn parse_direct(bytes: &[u8], attacks: Attacks) -> Option<Network> {
        let sizes = [(1, OUTPUTS), (1, 1), (inputs::COUNT, OUTPUTS), (inputs::COUNT, 1)];
        sizes.into_iter().find_map(|(buckets, outputs)| {
            let for_each_hidden = 768 * buckets * attacks.states() + 1 + 2 * outputs;
            let hidden = (bytes.len() / 2).checked_sub(outputs)? / for_each_hidden;
            let size = for_each_hidden * hidden + outputs;
            // bullet fills the file up to a multiple of 64 bytes. The engine needs a multiple
            // of 128 hidden neurons, for which no real file fits two of these.
            if hidden == 0 || hidden % 128 != 0 || bytes.len() != (2 * size).next_multiple_of(64) {
                return None;
            }
            let values = bytes.as_chunks::<2>().0[..size].iter().map(|b| i16::from_le_bytes(*b)).collect();
            Some(Network { inputs: Inputs::new(buckets, attacks), hidden, outputs, values, layers: None })
        })
    }

    fn size(&self) -> String {
        let layers = self.layers.as_ref().map_or(String::new(), |layers| format!(", layers: {}", layers.first));
        format!("king buckets: {}, attacks: {:?}, {} hidden neurons, outputs: {}{layers}",
            self.inputs.buckets(), self.inputs.attacks, self.hidden, self.outputs)
    }

    fn to_bytes(&self) -> Vec<u8> {
        let mut bytes: Vec<u8> = self.values.iter().flat_map(|value| value.to_le_bytes()).collect();
        bytes.extend(self.layers.iter().flat_map(Layers::to_bytes));
        bytes.resize(bytes.len().next_multiple_of(64), 0);
        bytes
    }

    /// The same network with 8 equal outputs. None if it has more than one already.
    fn with_copied_output(&self) -> Option<Network> {
        if self.outputs != 1 {
            return None;
        }
        let (before, output) = self.values.split_at((self.inputs.num_inputs() + 1) * self.hidden);
        let (weights, bias) = output.split_at(2 * self.hidden);
        let values = [before, &weights.repeat(OUTPUTS), &bias.repeat(OUTPUTS)].concat();
        Some(Network { inputs: self.inputs, hidden: self.hidden, outputs: OUTPUTS, values, layers: None })
    }

    /// The score for the side to move, on the scale of the training.
    #[cfg(test)]
    fn score(&self, board: &ChessBoard) -> i32 {
        self.scaled_score(board, SCALE).0
    }

    /// The score for the side to move, if the engine has this `SCALE`, and how many inputs of the
    /// first small layer were not zero, if there is one.
    fn scaled_score(&self, board: &ChessBoard, scale: i32) -> (i32, Active) {
        let (score, active) = self.unscaled_score(board);
        ((score as i64 * scale as i64 / (QA as i64 * QB as i64)) as i32, active)
    }

    pub fn unscaled_score(&self, board: &ChessBoard) -> (i32, Active) {
        let chosen = if self.outputs == 1 { 0 } else { ChooseOutput::default().bucket(board) as usize };
        let (inputs, rest) = self.values.split_at(self.inputs.num_inputs() * self.hidden);
        let (biases, rest) = rest.split_at(self.hidden);
        let mut hidden = [biases.to_vec(), biases.to_vec()];
        self.inputs.map_features(board, |own, theirs| {
            for (values, input) in hidden.iter_mut().zip([own, theirs]) {
                for (value, weight) in values.iter_mut().zip(&inputs[input * self.hidden..]) {
                    *value += weight;
                }
            }
        });
        if let Some(layers) = &self.layers {
            return layers.unscaled_score([&hidden[0], &hidden[1]], chosen);
        }
        let (weights, output_biases) = rest.split_at(2 * self.hidden * self.outputs);
        let weights = &weights[2 * self.hidden * chosen..][..2 * self.hidden];
        let sum: i64 = hidden.iter().flatten().zip(weights).map(|(&value, &weight)| {
            let value = value.clamp(0, QA) as i64;
            value * value * weight as i64
        }).sum();
        ((sum / QA as i64) as i32 + output_biases[chosen] as i32, Active::default())
    }
}

fn expected(score: f32) -> f32 {
    1.0 / (1.0 + (-score / SCALE as f32).exp())
}

/// The mean squared error, as in training.
fn error(boards: &[ChessBoard], mut score: impl FnMut(&ChessBoard) -> i32) -> f64 {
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

pub fn evaluate(folder: &str, attacks: Attacks, networks: &[&str]) -> io::Result<()> {
    let (train, test) = (sample(&data::train_file(folder))?, sample(&data::test_file(folder))?);
    println!("Error on {} positions trained on, and {} from other games:", train.len(), test.len());
    println!("  {:.5}  {:.5}  always equal", error(&train, |_| 0), error(&test, |_| 0));
    for file in networks {
        let network = Network::read(file, attacks)?;
        let mut active = Active::default();
        let mut score = |board: &ChessBoard| {
            let (score, some) = network.scaled_score(board, SCALE);
            active.add(some);
            score
        };
        println!("  {:.5}  {:.5}  {file} ({})", error(&train, &mut score), error(&test, &mut score), network.size());
        if network.layers.is_some() {
            println!("                    {}", active.describe());
        }
    }
    Ok(())
}

/// Prints the scores that the test `known_scores` in the engine's src/network.rs expects, if its
/// `SCALE` is this one.
pub fn scores(file: &str, attacks: Attacks, scale: i32) -> io::Result<()> {
    let network = Network::read(file, attacks)?;
    println!("Scores of {file} ({}), scale {scale}:", network.size());
    let mut all = Active::default();
    for fen in KNOWN {
        let (score, active) = network.scaled_score(&format!("{fen} | 0 | 0.5").parse().unwrap(), scale);
        all.add(active);
        println!("            (\"{fen}\", {score}),");
    }
    if network.layers.is_some() {
        println!("In these {} positions, {}.", KNOWN.len(), all.describe());
    }
    Ok(())
}

/// Writes a network with one output as one with 8 equal outputs, which gives the same scores.
/// The engine reads only networks with 8. Those with one never tell about attacks.
pub fn copy_output(old: &str, new: &str) -> io::Result<()> {
    let network = Network::read(old, Attacks::None)?
        .with_copied_output()
        .ok_or_else(|| io::Error::other(format!("{old} has {OUTPUTS} outputs already")))?;
    fs::write(new, network.to_bytes())
}

/// The numbers of a made-up network whose king buckets, states and outputs differ, with `copies`
/// times 768 inputs. The engine's test `made_up_network` has the same network and scores.
#[cfg(test)]
pub fn made_up(hidden: usize, copies: usize) -> Vec<i16> {
    let row = |weight: &dyn Fn(usize) -> usize, middle: i16| -> Vec<i16> {
        (0..hidden).map(|i| if i < 128 { weight(i) as i16 - middle } else { 0 }).collect()
    };
    let mut values = Vec::new();
    for input in 0..768 * copies {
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

/// The same inputs with made-up small layers, as quantised.bin. In each side, only the first 64
/// hidden values of both halves are used. The engine's `made_up_layers` makes the same.
#[cfg(test)]
pub fn made_up_with_layers(hidden: usize, copies: usize, first: usize) -> (Vec<i16>, Vec<u8>) {
    let used = |i: usize| (i % (hidden / 2) < 64).then_some(i / (hidden / 2) * 64 + i % (hidden / 2));
    let small = made_up(128, copies);
    let values: Vec<i16> = (0..(768 * copies + 1) * hidden)
        .map(|i| used(i % hidden).map_or(0, |used| small[i / hidden * 128 + used]))
        .collect();
    let mut bytes: Vec<u8> = values.iter().flat_map(|value| value.to_le_bytes()).collect();
    bytes.extend(layers::made_up::layers(hidden, first).to_bytes());
    bytes.resize(bytes.len().next_multiple_of(64), 0);
    (values, bytes)
}

#[cfg(test)]
pub const ALL_ATTACKS: [Attacks; 4] = [Attacks::None, Attacks::Attacked, Attacks::Hanging, Attacks::Both];

/// Its scores before they are scaled, for positions that use different outputs and buckets.
#[cfg(test)]
pub fn made_up_scores(buckets: usize, attacks: Attacks) -> [(&'static str, i32); 10] {
    // In the order of `ALL_ATTACKS`, without and with king buckets.
    [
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
    ]
    .map(|(fen, one, several)| (fen, if buckets == 1 { one } else { several }[attacks as usize]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hidden neurons and king buckets.
    const SIZES: [(usize, usize); 6] =
        [(128, 1), (256, 1), (1024, 1), (128, inputs::COUNT), (256, inputs::COUNT), (1024, inputs::COUNT)];

    /// Every size with every kind of inputs.
    fn networks() -> impl Iterator<Item = ((usize, usize), Attacks)> {
        SIZES.into_iter().flat_map(|size| ALL_ATTACKS.map(|attacks| (size, attacks)))
    }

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
        for ((hidden, buckets), attacks) in networks() {
            let values = made_up(hidden, buckets * attacks.states());
            let network = Network { inputs: Inputs::new(buckets, attacks), hidden, outputs: OUTPUTS, values, layers: None };
            let file = network.to_bytes();
            let network = Network::parse(&file, attacks).unwrap();
            assert_eq!((network.hidden, network.inputs.buckets(), network.outputs), (hidden, buckets, OUTPUTS));
            assert!(network.with_copied_output().is_none());
            for (fen, score) in made_up_scores(buckets, attacks) {
                assert_eq!(network.unscaled_score(&board(fen)).0, score, "{attacks:?}: {fen}");
            }
            // The wrong kind is refused if it has another number of states.
            for other in ALL_ATTACKS {
                assert_eq!(Network::parse(&file, other).is_some(), other.states() == attacks.states());
            }
        }
    }

    /// With king buckets. The engine's test with this name has the same scores.
    #[test]
    fn made_up_network_with_layers() {
        for (attacks, first, scores) in [
            (Attacks::None, 8, [-11767, 1895, 12666, 12226, -9299, -17384, 11106, -5562, -22049, -491]),
            (Attacks::None, 16, [-18047, 9199, -7642, 18818, -8361, -25233, 16095, -27465, 17487, -17580]),
            (Attacks::Both, 8, [-1759, -29468, -1724, 7823, -6363, -8511, 19185, -5459, -13489, -14665]),
            (Attacks::Both, 16, [-8244, -31127, -9147, 29188, -9891, 8741, 17244, -21684, 13326, -34196]),
        ] {
            for hidden in [128, 512, 1024] {
                let (_, file) = made_up_with_layers(hidden, inputs::COUNT * attacks.states(), first);
                let network = Network::parse(&file, attacks).unwrap();
                assert_eq!(network.to_bytes(), file);
                let found = made_up_scores(inputs::COUNT, attacks).map(|(fen, _)| network.unscaled_score(&board(fen)).0);
                assert_eq!(found, scores, "{attacks:?}, {first}, {hidden} hidden");
            }
        }
    }

    /// No two kinds of networks have files of the same size, if the kind of attacks is known.
    #[test]
    fn the_size_of_the_file_tells_the_network() {
        for attacks in ALL_ATTACKS {
            let mut sizes = std::collections::HashMap::new();
            for hidden in (128..=4096).step_by(128) {
                for buckets in [1, inputs::COUNT] {
                    let before = 2 * (768 * buckets * attacks.states() + 1) * hidden;
                    let direct = [1, OUTPUTS].map(|outputs| (0, outputs, 2 * outputs * (2 * hidden + 1)));
                    let layered = layers::SIZES.map(|first| (first, OUTPUTS, layers::file_size(hidden, first)));
                    for (first, outputs, after) in direct.into_iter().chain(layered) {
                        let size = (before + after).next_multiple_of(64);
                        let other = sizes.insert(size, (hidden, buckets, outputs, first));
                        assert_eq!(other, None, "{attacks:?}: {hidden}, {buckets}, {outputs}, {first}");
                    }
                }
            }
        }
    }

    #[test]
    fn copied_outputs_give_the_same_scores() {
        for (hidden, buckets) in SIZES {
            let mut values = made_up(hidden, buckets);
            values.truncate((768 * buckets + 3) * hidden + 1);
            let old = Network { inputs: Inputs::new(buckets, Attacks::None), hidden, outputs: 1, values, layers: None };
            let old = Network::parse(&old.to_bytes(), Attacks::None).unwrap();
            assert_eq!((old.hidden, old.inputs.buckets(), old.outputs), (hidden, buckets, 1));
            let new = Network::parse(&old.with_copied_output().unwrap().to_bytes(), Attacks::None).unwrap();
            assert_eq!((new.hidden, new.inputs.buckets(), new.outputs), (hidden, buckets, OUTPUTS));
            for (fen, _) in made_up_scores(buckets, Attacks::None) {
                assert_eq!(new.unscaled_score(&board(fen)).0, old.unscaled_score(&board(fen)).0, "{fen}");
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
        assert!(Network::parse(&bytes, Attacks::None).is_none());
        bytes.resize(bytes.len().next_multiple_of(64), 0);
        let network = Network::parse(&bytes, Attacks::None).unwrap();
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
