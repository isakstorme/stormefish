//! The inputs of the network, with or without king buckets.

use bullet::game::inputs::{Chess768, ChessBucketsMirrored, SparseInputType};
use bulletformat::ChessBoard;

// The same file as in the engine.
#[path = "../../../src/king_buckets.rs"]
mod king_buckets;
pub use king_buckets::COUNT;

/// One for each piece on each square, seen from the side to move and from the other side.
/// With king buckets, there are as many for each area of the own king, and the board is
/// mirrored if that king is on files e to h.
#[derive(Clone, Copy)]
pub enum Inputs {
    Plain,
    KingBuckets(ChessBucketsMirrored),
}

impl Inputs {
    /// For 1 bucket, or as many as in src/king_buckets.rs of the engine.
    pub fn new(buckets: usize) -> Inputs {
        match buckets {
            1 => Inputs::Plain,
            COUNT => Inputs::KingBuckets(ChessBucketsMirrored::new(king_buckets::LAYOUT)),
            _ => panic!("a network has 1 or {COUNT} king buckets, not {buckets}"),
        }
    }

    pub fn buckets(&self) -> usize {
        self.num_inputs() / 768
    }
}

impl SparseInputType for Inputs {
    type RequiredDataType = ChessBoard;

    fn num_inputs(&self) -> usize {
        match self {
            Inputs::Plain => Chess768.num_inputs(),
            Inputs::KingBuckets(inputs) => inputs.num_inputs(),
        }
    }

    fn max_active(&self) -> usize {
        Chess768.max_active()
    }

    fn map_features<F: FnMut(usize, usize)>(&self, board: &ChessBoard, f: F) {
        match self {
            Inputs::Plain => Chess768.map_features(board, f),
            Inputs::KingBuckets(inputs) => inputs.map_features(board, f),
        }
    }

    fn shorthand(&self) -> String {
        match self {
            Inputs::Plain => Chess768.shorthand(),
            Inputs::KingBuckets(inputs) => inputs.shorthand(),
        }
    }

    fn description(&self) -> String {
        match self {
            Inputs::Plain => Chess768.description(),
            Inputs::KingBuckets(inputs) => inputs.description(),
        }
    }
}
