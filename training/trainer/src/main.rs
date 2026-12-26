//! Trains a neural network for Stormefish with bullet, on positions from
//! examples/selfplay.rs. See training/README.md.
//!
//!   trainer prepare <folder> <games.bin>...     mix the positions, keep some games apart
//!   trainer train <folder> <name> [superbatches]
//!   trainer evaluate <folder> <quantised.bin>...  the error on both sets

mod data;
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

// The settings of the training. Write them in the log in training/README.md.

/// Neurons in the hidden layer, for each side.
const HIDDEN: usize = 128;
/// Centipawns at which the expected result is 73%.
const SCALE: i32 = 400;
/// What to learn: this share of the game's result, and the rest from the score.
const RESULT_SHARE: f32 = 0.3;
/// One superbatch is about 100 million positions.
const SUPERBATCHES: usize = 30;
const BATCH: usize = 16_384;
const BATCHES_PER_SUPERBATCH: usize = 6_104;
/// The learning rate falls from the first to the second.
const LEARNING_RATE: (f32, f32) = (0.001, 0.00001);
/// One is this number in the hidden layer and in the output weights.
const QA: i16 = 255;
const QB: i16 = 64;

const USAGE: &str = "usage: trainer prepare <folder> <games.bin>...
       trainer train <folder> <name> [superbatches]
       trainer evaluate <folder> <quantised.bin>...";

fn train(folder: &str, name: &str, superbatches: usize) {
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
        // (768 -> HIDDEN)x2 -> 1
        .build(|builder, own_inputs, their_inputs| {
            let l0 = builder.new_affine("l0", 768, HIDDEN);
            let l1 = builder.new_affine("l1", 2 * HIDDEN, 1);
            let own = l0.forward(own_inputs).screlu();
            let theirs = l0.forward(their_inputs).screlu();
            l1.forward(own.concat(theirs))
        });
    let schedule = TrainingSchedule {
        net_id: name.to_string(),
        eval_scale: SCALE as f32,
        steps: TrainingSteps {
            batch_size: BATCH,
            batches_per_superbatch: BATCHES_PER_SUPERBATCH,
            start_superbatch: 1,
            end_superbatch: superbatches,
        },
        wdl_scheduler: wdl::ConstantWDL { value: RESULT_SHARE },
        lr_scheduler: lr::CosineDecayLR {
            initial_lr: LEARNING_RATE.0,
            final_lr: LEARNING_RATE.1,
            final_superbatch: superbatches,
        },
        save_rate: 5,
    };
    let settings =
        LocalSettings { threads: 4, test_set: None, output_directory: "checkpoints", batch_queue_size: 64 };
    trainer.run(&schedule, &settings, &DirectSequentialDataLoader::new(&[&data::train_file(folder)]));
}

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["prepare", folder, files @ ..] if !files.is_empty() => data::prepare(folder, files),
        ["train", folder, name] => Ok(train(folder, name, SUPERBATCHES)),
        ["train", folder, name, superbatches] => Ok(train(folder, name, superbatches.parse().expect(USAGE))),
        ["evaluate", folder, networks @ ..] if !networks.is_empty() => network::evaluate(folder, networks),
        _ => Err(std::io::Error::other(USAGE)),
    }
}
