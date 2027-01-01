//! Trains a neural network for Stormefish with bullet, on positions from
//! examples/selfplay.rs or Leela Chess Zero. See training/README.md.
//!
//!   trainer prepare <folder> <games.bin>...     mix the positions, keep some games apart
//!   trainer prepare-leela <folder> <file>...     the same for binpack files of Leela's games
//!   trainer train <folder> <name> <hidden> <king buckets: yes|no> <attacks> <layers> <result share> <superbatches> <first rate> <last rate>
//!   trainer evaluate <folder> <attacks> <quantised.bin>...  the error on both sets
//!   trainer scores <attacks> <quantised.bin> [scale=400]    for the test in src/network.rs
//!   trainer copy-output <old.bin> <new.bin>       makes 8 equal outputs from one
//!
//! <attacks> is what the inputs tell about attacks: none, attacked, hanging or both. A file does
//! not tell the kind, so it must be the one of the training. <layers> is the number of values in
//! the first of two small layers, 8 or 16, or none.

// The attacks are computed by the engine's own code, so that both always agree.
#[allow(dead_code)]
#[path = "../../../src/attacks.rs"]
mod attacks;
#[allow(dead_code)]
#[path = "../../../src/bitboard.rs"]
mod bitboard;
#[allow(dead_code)]
#[path = "../../../src/piece_states.rs"]
mod piece_states;
#[allow(dead_code)]
#[path = "../../../src/types.rs"]
mod types;

mod data;
mod inputs;
mod layers;
mod leela;
mod network;

use bullet::{
    game::{inputs::SparseInputType, outputs::MaterialCount},
    nn::{
        InitSettings, Shape,
        optimiser::{AdamW, AdamWOptimiser, AdamWParams},
    },
    trainer::{
        save::SavedFormat,
        schedule::{TrainingSchedule, TrainingSteps, lr, wdl},
        settings::LocalSettings,
    },
    value::{ValueTrainer, ValueTrainerBuilder, loader::DirectSequentialDataLoader},
};
use inputs::Inputs;

// The settings that are the same for every training. The others are arguments, with their
// defaults in train.sh. Write both in the log in training/README.md.

/// Centipawns at which the expected result is 73%.
const SCALE: i32 = 400;
/// `evaluate` compares with this share of the game's result, and the rest from the score,
/// for every network, so that the errors in the log can be compared. The training has a share
/// of its own, as an argument.
const RESULT_SHARE: f32 = 0.3;
const BATCH: usize = 16_384;
/// One superbatch is about 100 million positions.
const BATCHES_PER_SUPERBATCH: usize = 6_104;
/// One is this number in the hidden layer and in the output weights.
const QA: i16 = 255;
const QB: i16 = 64;
/// The number of pieces on the board decides which output is used: 2 to 5 pieces the first,
/// 6 to 9 the second, and so on, and 30 to 32 the last. The engine has the same rule.
const OUTPUTS: usize = 8;
type ChooseOutput = MaterialCount<OUTPUTS>;
/// The weights stay between plus and minus this, which is bullet's own limit. The engine's
/// test `numbers_stay_in_range` needs it: 63 weights and a bias must fit in an i16.
const MAX_WEIGHT: f32 = 1.98;

const USAGE: &str = "usage: trainer prepare <folder> <games.bin>...
       trainer prepare-leela <folder> <file.binpack>...
       trainer train <folder> <name> <hidden> <king buckets: yes|no> <attacks> <layers> <result share> <superbatches> <first rate> <last rate>
       trainer evaluate <folder> <attacks> <quantised.bin>...
       trainer scores <attacks> <quantised.bin> [scale=400]
       trainer copy-output <old.bin> <new.bin>
<attacks>: none, attacked, hanging or both, as in the training
<layers>: none, 8 or 16";

/// How the weights are written to quantised.bin, which src/network.rs in the engine reads.
/// `copies` is how many weights share a part, as in `new_trainer`.
fn save_format(hidden: usize, copies: usize, layers: Option<usize>) -> Vec<SavedFormat> {
    let inputs = SavedFormat::id("l0w").transform(move |weights, own| {
        if copies == 1 {
            return own;
        }
        // The engine needs only the sums.
        let shared = weights.get("shared").values.f32().repeat(copies);
        own.iter().zip(shared).map(|(own, shared)| own + shared).collect()
    });
    let mut format = vec![
        inputs.round().quantise::<i16>(QA),
        SavedFormat::id("l0b").round().quantise::<i16>(QA),
    ];
    if let Some(first) = layers {
        format.extend(layers::save_format(hidden, first));
        return format;
    }
    format.extend([
        // Without `transpose`, the weights of the 8 outputs would be mixed. This way, those
        // of each output are next to each other, so the engine reads only the ones it needs.
        SavedFormat::id("l1w").transpose().round().quantise::<i16>(QB),
        SavedFormat::id("l1b").round().quantise::<i16>(QA * QB),
    ]);
    format
}

/// A new network with `hidden` neurons in the hidden layer, for each side, and small layers
/// after it if `layers` is the size of the first.
///
/// With king buckets or states of pieces, each input weight is the sum of one for its bucket and
/// state, and one that all of them share. So what is rare in the data also learns from the
/// others. This is known as a factoriser, and comes from bullet's example `3_input_buckets.rs`.
fn new_trainer(hidden: usize, inputs: Inputs, layers: Option<usize>) -> ValueTrainer<AdamWOptimiser, Inputs, ChooseOutput> {
    let copies = inputs.num_inputs() / 768;
    let mut trainer = ValueTrainerBuilder::default()
        .dual_perspective()
        .optimiser(AdamW)
        .inputs(inputs)
        .output_buckets(ChooseOutput::default())
        .save_format(&save_format(hidden, copies, layers))
        .loss_fn(|output, target| output.sigmoid().squared_error(target))
        // (768 x buckets x states -> hidden)x2 -> OUTPUTS, or with the layers of layers.rs
        .build(|builder, own_inputs, their_inputs, chosen| {
            let mut l0 = builder.new_affine("l0", 768 * copies, hidden);
            if layers.is_some() {
                // Only 32 inputs are ever not zero. With the smaller weights that bullet starts
                // with, all products would be rounded down to zero, and nothing would learn.
                l0.init_with_effective_input_size(32);
            }
            if copies > 1 {
                let shared = builder.new_weights("shared", Shape::new(hidden, 768), InitSettings::Zeroed);
                l0.weights = l0.weights + shared.repeat(copies);
            }
            if let Some(first) = layers {
                let sides = [l0.forward(own_inputs), l0.forward(their_inputs)];
                return layers::forward(builder, hidden, first, sides, chosen);
            }
            let l1 = builder.new_affine("l1", 2 * hidden, OUTPUTS);
            let own = l0.forward(own_inputs).screlu();
            let theirs = l0.forward(their_inputs).screlu();
            l1.forward(own.concat(theirs)).select(chosen)
        });
    if copies > 1 {
        let half = MAX_WEIGHT / 2.0;
        let half = AdamWParams { max_weight: half, min_weight: -half, ..Default::default() };
        trainer.optimiser.set_params_for_weight("l0w", half);
        trainer.optimiser.set_params_for_weight("shared", half);
    }
    trainer
}

/// Trains a network with `hidden` neurons in the hidden layer, for each side. It learns
/// `result_share` of the game's result, and the rest from the score. The learning rate falls from the first to the second of `rates`. The checkpoints are in
/// checkpoints/<name>-<hidden>-<superbatch>. `prepare` or `prepare-leela` made the folder.
fn train(
    folder: &str,
    name: &str,
    hidden: usize,
    inputs: Inputs,
    layers: Option<usize>,
    result_share: f32,
    superbatches: usize,
    rates: (f32, f32),
) {
    let net_id = format!("{name}-{hidden}");
    println!(
        "Training {net_id}: ({} -> {hidden})x2 -> {OUTPUTS}, layers: {layers:?}, {result_share} of the result, {superbatches} superbatches, learning rate {} to {}",
        inputs.shorthand(), rates.0, rates.1
    );
    let mut trainer = new_trainer(hidden, inputs, layers);
    let from_leela = std::path::Path::new(&leela::train_file(folder)).exists();
    let schedule = TrainingSchedule {
        net_id,
        // The engine still multiplies the output by SCALE.
        eval_scale: if from_leela { leela::LEELA_SCALE } else { SCALE } as f32,
        steps: TrainingSteps {
            batch_size: BATCH,
            batches_per_superbatch: BATCHES_PER_SUPERBATCH,
            start_superbatch: 1,
            end_superbatch: superbatches,
        },
        wdl_scheduler: wdl::ConstantWDL { value: result_share },
        lr_scheduler: lr::CosineDecayLR {
            initial_lr: rates.0,
            final_lr: rates.1,
            final_superbatch: superbatches,
        },
        save_rate: 5,
    };
    let settings =
        LocalSettings { threads: 4, test_set: None, output_directory: "checkpoints", batch_queue_size: 64 };
    if from_leela {
        trainer.run(&schedule, &settings, &leela::loader(folder));
    } else {
        trainer.run(&schedule, &settings, &DirectSequentialDataLoader::new(&[&data::train_file(folder)]));
    }
}

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let kind = |attacks: &str| inputs::parse_attacks(attacks).expect(USAGE);
    match args.as_slice() {
        ["prepare", folder, files @ ..] if !files.is_empty() => data::prepare(folder, files),
        ["prepare-leela", folder, files @ ..] if !files.is_empty() => {
            let open = |file| std::fs::File::open(file).map(std::io::BufReader::new);
            leela::prepare(folder, files.iter().map(open).collect::<std::io::Result<_>>()?)
        }
        ["train", folder, name, hidden, buckets @ ("yes" | "no"), attacks, layers, share, superbatches, first, last] => {
            let inputs = Inputs::new(if *buckets == "yes" { inputs::COUNT } else { 1 }, kind(attacks));
            let layers = layers::parse(layers).expect(USAGE);
            let share = share.parse().ok().filter(|share| (0.0..=1.0).contains(share)).expect(USAGE);
            let rates = (first.parse().expect(USAGE), last.parse().expect(USAGE));
            Ok(train(folder, name, hidden.parse().expect(USAGE), inputs, layers, share, superbatches.parse().expect(USAGE), rates))
        }
        ["evaluate", folder, attacks, networks @ ..] if !networks.is_empty() => {
            network::evaluate(folder, kind(attacks), networks)
        }
        ["scores", attacks, network] => network::scores(network, kind(attacks), SCALE),
        ["scores", attacks, network, scale] => network::scores(network, kind(attacks), scale.parse().expect(USAGE)),
        ["copy-output", old, new] => network::copy_output(old, new),
        _ => Err(std::io::Error::other(USAGE)),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use bullet::game::outputs::OutputBuckets;
    use bullet_compiler::ir::NodeId;
    use bullet_compiler::tensor::TValue;
    use bullet_trainer::model::ModelWeights;
    use bulletformat::ChessBoard;
    use inputs::Attacks;

    use super::*;

    /// The network as it is trained gives the same scores as the finished file. bullet can
    /// compute the first without a graphics card, but not train.
    #[test]
    fn training_and_file_give_the_same_scores() {
        for buckets in [1, inputs::COUNT] {
            for attacks in network::ALL_ATTACKS {
                compare_training_and_file(buckets, attacks);
            }
        }
    }

    /// The same with small layers, which round down several times. The scores differ by at most
    /// 25, or 0.6 centipawns with a `SCALE` of 400.
    #[test]
    fn training_and_file_give_similar_scores_with_layers() {
        for buckets in [1, inputs::COUNT] {
            for attacks in network::ALL_ATTACKS {
                for first in layers::SIZES {
                    compare_layers(buckets, attacks, first);
                }
            }
        }
    }

    fn compare_layers(buckets: usize, attacks: Attacks, first: usize) {
        let hidden = 256;
        let inputs = Inputs::new(buckets, attacks);
        let copies = buckets * attacks.states();
        let trainer = new_trainer(hidden, inputs, Some(first));
        let mut weights = trainer.optimiser.cpu_weights().unwrap().clone();
        let (values, made_up) = network::made_up_with_layers(hidden, copies, first);
        let (own, biases) = values.split_at(768 * copies * hidden);
        let numbers = |values: &[i16]| values.iter().map(|&n| n as f32 / QA as f32).collect();
        set_input_weights(&mut weights, numbers(own), copies, hidden);
        // A tiny bit more, because a product that is exactly a whole number could otherwise be
        // rounded down to the one below it. That is less than the file can tell.
        let biases = biases.iter().map(|&n| (n as f32 + 0.0005) / QA as f32).collect();
        assert!(weights.set("l0b", TValue::F32(biases)));
        for (name, values) in layers::made_up::trained(hidden, first) {
            assert!(weights.set(name, TValue::F32(values)), "{name}");
        }
        let file = weights.to_quantised_buffer(&save_format(hidden, copies, Some(first)), true).unwrap();
        // bullet fills the end with something else.
        assert_eq!(file.len(), made_up.len());
        let size = 2 * values.len() + layers::file_size(hidden, first);
        assert!(file[..size] == made_up[..size], "{attacks:?}, {first}: another file");
        let file = network::Network::parse(&file, attacks).unwrap();
        for (fen, _) in network::made_up_scores(buckets, attacks) {
            let board: ChessBoard = format!("{fen} | 0 | 0.5").parse().unwrap();
            let trained = trained_score(&trainer, &weights, inputs, &board);
            let score = file.unscaled_score(&board).0;
            assert!((trained - score as f32).abs() <= 25.0, "{fen}: {trained}, not {score}");
        }
    }

    fn compare_training_and_file(buckets: usize, attacks: Attacks) {
        let hidden = 128;
        let inputs = Inputs::new(buckets, attacks);
        let copies = buckets * attacks.states();
        let made_up = network::made_up(hidden, copies);
        let trainer = new_trainer(hidden, inputs, None);
        let mut weights = trainer.optimiser.cpu_weights().unwrap().clone();
        let numbers = |from: usize, len: usize, one: f32| -> Vec<f32> {
            made_up[from..from + len].iter().map(|&n| n as f32 / one).collect()
        };
        // bullet has the weights of all outputs for the first hidden value, then for the
        // second, and so on.
        let before_outputs = (768 * copies + 1) * hidden;
        let by_output = numbers(before_outputs, OUTPUTS * 2 * hidden, QB as f32);
        let mixed = (0..by_output.len()).map(|i| by_output[i % OUTPUTS * 2 * hidden + i / OUTPUTS]).collect();
        set_input_weights(&mut weights, numbers(0, 768 * copies * hidden, QA as f32), copies, hidden);
        for (name, values) in [
            ("l0b", numbers(before_outputs - hidden, hidden, QA as f32)),
            ("l1w", mixed),
            ("l1b", numbers(before_outputs + 2 * OUTPUTS * hidden, OUTPUTS, QA as f32 * QB as f32)),
        ] {
            assert!(weights.set(name, TValue::F32(values)), "{name}");
        }
        let file = weights.to_quantised_buffer(&save_format(hidden, copies, None), true).unwrap();
        let file = network::Network::parse(&file, attacks).unwrap();
        assert_eq!(file.values, made_up);

        for (fen, score) in network::made_up_scores(buckets, attacks) {
            let board: ChessBoard = format!("{fen} | 0 | 0.5").parse().unwrap();
            let trained = trained_score(&trainer, &weights, inputs, &board);
            // The file's arithmetic rounds down once.
            assert!((trained - score as f32).abs() <= 1.5, "{fen}: {trained}, not {score}");
            assert_eq!(file.unscaled_score(&board).0, score, "{fen}");
        }
    }

    /// Sets the input weights so that their sums with the shared ones are `own`.
    fn set_input_weights(weights: &mut ModelWeights, mut own: Vec<f32>, copies: usize, hidden: usize) {
        if copies > 1 {
            // Any shared weights, which the others make up for.
            let shared: Vec<f32> = (0..768 * hidden).map(|i| (i % 23) as f32 / QA as f32).collect();
            own.iter_mut().zip(shared.repeat(copies)).for_each(|(own, shared)| *own -= shared);
            assert!(weights.set("shared", TValue::F32(shared)));
        }
        assert!(weights.set("l0w", TValue::F32(own)));
    }

    /// The output of the network as it is trained, on the scale of the file.
    fn trained_score(
        trainer: &ValueTrainer<AdamWOptimiser, Inputs, ChooseOutput>,
        weights: &ModelWeights,
        inputs: Inputs,
        board: &ChessBoard,
    ) -> f32 {
        let definition = trainer.optimiser.definition();
        let (mut graph, nodes) = definition.ir().lower(1).unwrap();
        let output = nodes[&definition.outputs()[0].0];
        graph.register_output(output);
        let results = graph.evaluate(graph_values(trainer, &nodes, weights, inputs, board)).unwrap().unwrap();
        results[&output].f32()[0] * QA as f32 * QB as f32
    }

    /// The weights, and the inputs for a position whose expected result is 0.
    fn graph_values(
        trainer: &ValueTrainer<AdamWOptimiser, Inputs, ChooseOutput>,
        nodes: &BTreeMap<NodeId, NodeId>,
        weights: &ModelWeights,
        inputs: Inputs,
        board: &ChessBoard,
    ) -> BTreeMap<NodeId, TValue> {
        let definition = trainer.optimiser.definition();
        let (mut own, mut theirs) = (vec![-1; 32], vec![-1; 32]);
        let mut i = 0;
        inputs.map_features(board, |for_us, for_them| {
            (own[i], theirs[i]) = (for_us as i32, for_them as i32);
            i += 1;
        });
        let chosen = ChooseOutput::default().bucket(board) as i32;
        let mut values = BTreeMap::new();
        for (id, (name, _)) in definition.ir().weights() {
            values.insert(nodes[id], weights.get(name).values.clone());
        }
        for (id, name) in definition.ir().inputs() {
            let value = match name.as_str() {
                "stm" => TValue::I32(own.clone()),
                "nstm" => TValue::I32(theirs.clone()),
                "buckets" => TValue::I32(vec![chosen]),
                _ => TValue::F32(vec![0.0]),
            };
            values.insert(nodes[id], value);
        }
        values
    }

    /// From the weights it starts with, the training finds better ones in every layer. This needs
    /// no graphics card, because bullet can also compute the gradients without one.
    #[test]
    fn networks_with_layers_learn() {
        for buckets in [1, inputs::COUNT] {
            for first in layers::SIZES {
                let inputs = Inputs::new(buckets, Attacks::None);
                let boards = network::made_up_scores(buckets, Attacks::None);
                // The first weights are random, so a few positions can have a layer of zeros.
                let learned = boards.iter().filter(|(fen, _)| learns(inputs, first, fen)).count();
                assert!(learned >= 7, "{buckets}, {first}: only {learned} of 10");
            }
        }
    }

    /// Whether a new network learns that this position is lost, with a change in every layer.
    fn learns(inputs: Inputs, first: usize, fen: &str) -> bool {
        let trainer = new_trainer(128, inputs, Some(first));
        let mut weights = trainer.optimiser.cpu_weights().unwrap().clone();
        let board: ChessBoard = format!("{fen} | 0 | 0.5").parse().unwrap();
        let definition = trainer.optimiser.definition();
        let (function, gradients, _) = definition.lower_backward(&Default::default(), 1, false, false).unwrap();
        let loss = function.map()[&definition.loss().unwrap()];
        let mut losses = Vec::new();
        let mut all_change = true;
        for _ in 0..20 {
            let values = graph_values(&trainer, function.map(), &weights, inputs, &board);
            let results = function.ir().evaluate(values).unwrap().unwrap();
            losses.push(results[&loss].f32()[0]);
            for (id, (name, _)) in definition.ir().weights() {
                let gradient = results[&gradients[id]].f32();
                all_change &= gradient.iter().any(|&g| g != 0.0);
                let new = weights.get(name).values.f32().iter().zip(gradient).map(|(w, g)| w - 0.1 * g).collect();
                assert!(weights.set(name, TValue::F32(new)));
            }
        }
        all_change && losses[19] < 0.8 * losses[0]
    }
}
