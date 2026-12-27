//! Trains a neural network for Stormefish with bullet, on positions from
//! examples/selfplay.rs or Leela Chess Zero. See training/README.md.
//!
//!   trainer prepare <folder> <games.bin>...     mix the positions, keep some games apart
//!   trainer prepare-leela <folder> < <file>      the same for a binpack file of Leela's games
//!   trainer train <folder> <name> <hidden> <superbatches> <first rate> <last rate>
//!   trainer evaluate <folder> <quantised.bin>...  the error on both sets
//!   trainer scores <quantised.bin> [scale=400]    for the test in src/network.rs

mod data;
mod leela;
mod network;

use bullet::{
    game::inputs::Chess768,
    nn::optimiser::AdamW,
    trainer::{
        save::SavedFormat,
        schedule::{TrainingSchedule, TrainingSteps, lr, wdl},
        settings::LocalSettings,
    },
    value::{ValueTrainerBuilder, loader::DirectSequentialDataLoader},
};

// The settings that are the same for every training. The others are arguments, with their
// defaults in train.sh. Write both in the log in training/README.md.

/// Centipawns at which the expected result is 73%.
const SCALE: i32 = 400;
/// What to learn: this share of the game's result, and the rest from the score.
const RESULT_SHARE: f32 = 0.3;
const BATCH: usize = 16_384;
/// One superbatch is about 100 million positions.
const BATCHES_PER_SUPERBATCH: usize = 6_104;
/// One is this number in the hidden layer and in the output weights.
const QA: i16 = 255;
const QB: i16 = 64;

const USAGE: &str = "usage: trainer prepare <folder> <games.bin>...
       trainer prepare-leela <folder> < <file.binpack>
       trainer train <folder> <name> <hidden> <superbatches> <first rate> <last rate>
       trainer evaluate <folder> <quantised.bin>...
       trainer scores <quantised.bin> [scale=400]";

/// Trains a network with `hidden` neurons in the hidden layer, for each side. The learning
/// rate falls from the first to the second of `rates`. The checkpoints are in
/// checkpoints/<name>-<hidden>-<superbatch>. `prepare` or `prepare-leela` made the folder.
fn train(folder: &str, name: &str, hidden: usize, superbatches: usize, rates: (f32, f32)) {
    let net_id = format!("{name}-{hidden}");
    println!(
        "Training {net_id}: (768 -> {hidden})x2 -> 1, {superbatches} superbatches, learning rate {} to {}",
        rates.0, rates.1
    );
    let mut trainer = ValueTrainerBuilder::default()
        .dual_perspective()
        .optimiser(AdamW)
        .inputs(Chess768)
        .save_format(&[
            SavedFormat::id("l0w").round().quantise::<i16>(QA),
            SavedFormat::id("l0b").round().quantise::<i16>(QA),
            SavedFormat::id("l1w").round().quantise::<i16>(QB),
            SavedFormat::id("l1b").round().quantise::<i16>(QA * QB),
        ])
        .loss_fn(|output, target| output.sigmoid().squared_error(target))
        // (768 -> hidden)x2 -> 1
        .build(|builder, own_inputs, their_inputs| {
            let l0 = builder.new_affine("l0", 768, hidden);
            let l1 = builder.new_affine("l1", 2 * hidden, 1);
            let own = l0.forward(own_inputs).screlu();
            let theirs = l0.forward(their_inputs).screlu();
            l1.forward(own.concat(theirs))
        });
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
        wdl_scheduler: wdl::ConstantWDL { value: RESULT_SHARE },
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
    match args.as_slice() {
        ["prepare", folder, files @ ..] if !files.is_empty() => data::prepare(folder, files),
        ["prepare-leela", folder] => leela::prepare(folder, std::io::stdin().lock()),
        ["train", folder, name, hidden, superbatches, first, last] => {
            let rates = (first.parse().expect(USAGE), last.parse().expect(USAGE));
            Ok(train(folder, name, hidden.parse().expect(USAGE), superbatches.parse().expect(USAGE), rates))
        }
        ["evaluate", folder, networks @ ..] if !networks.is_empty() => network::evaluate(folder, networks),
        ["scores", network] => network::scores(network, SCALE),
        ["scores", network, scale] => network::scores(network, scale.parse().expect(USAGE)),
        _ => Err(std::io::Error::other(USAGE)),
    }
}
