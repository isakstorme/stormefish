//! The inputs of the network, with or without king buckets and what they tell about attacks.

use bullet::game::inputs::{Chess768, ChessBucketsMirrored, SparseInputType};
use bulletformat::ChessBoard;

use crate::bitboard::BitBoard;
pub use crate::piece_states::Attacks;
use crate::piece_states::States;
use crate::types::Square;

// The same file as in the engine.
#[path = "../../../src/king_buckets.rs"]
mod king_buckets;
pub use king_buckets::COUNT;

/// One for each piece on each square, seen from the side to move and from the other side.
/// With king buckets, there are as many for each area of the own king, and the board is
/// mirrored if that king is on files e to h. If they tell about attacks, there are as many
/// again for each state of a piece, inside each king bucket.
#[derive(Clone, Copy)]
pub struct Inputs {
    kings: Option<ChessBucketsMirrored>,
    pub attacks: Attacks,
}

/// The name of each kind as an argument, as in train.sh.
pub fn parse_attacks(name: &str) -> Option<Attacks> {
    match name {
        "none" => Some(Attacks::None),
        "attacked" => Some(Attacks::Attacked),
        "hanging" => Some(Attacks::Hanging),
        "both" => Some(Attacks::Both),
        _ => None,
    }
}

impl Inputs {
    /// For 1 bucket, or as many as in src/king_buckets.rs of the engine.
    pub fn new(buckets: usize, attacks: Attacks) -> Inputs {
        let kings = match buckets {
            1 => None,
            COUNT => Some(ChessBucketsMirrored::new(king_buckets::LAYOUT)),
            _ => panic!("a network has 1 or {COUNT} king buckets, not {buckets}"),
        };
        Inputs { kings, attacks }
    }

    pub fn buckets(&self) -> usize {
        if self.kings.is_some() { COUNT } else { 1 }
    }

    /// The inputs without the states.
    fn map_places(&self, board: &ChessBoard, f: impl FnMut(usize, usize)) {
        match self.kings {
            None => Chess768.map_features(board, f),
            Some(kings) => kings.map_features(board, f),
        }
    }
}

/// The states of the pieces. The board is stored as if the side to move were White, which makes
/// no difference to them.
fn states(board: &ChessBoard, attacks: Attacks) -> States {
    let (mut colors, mut pieces) = ([BitBoard::EMPTY; 2], [BitBoard::EMPTY; 6]);
    for (piece, square) in *board {
        let square = BitBoard(1 << square);
        colors[(piece >> 3) as usize] |= square;
        pieces[(piece & 7) as usize] |= square;
    }
    States::new(attacks, &colors, &pieces)
}

impl SparseInputType for Inputs {
    type RequiredDataType = ChessBoard;

    fn num_inputs(&self) -> usize {
        768 * self.buckets() * self.attacks.states()
    }

    fn max_active(&self) -> usize {
        Chess768.max_active()
    }

    fn map_features<F: FnMut(usize, usize)>(&self, board: &ChessBoard, mut f: F) {
        if self.attacks == Attacks::None {
            return self.map_places(board, f);
        }
        let states = states(board, self.attacks);
        // bullet lists the pieces in the order of their squares, from a1 to h8.
        let mut squares = BitBoard(board.occ());
        self.map_places(board, |own, theirs| {
            let square: Square = squares.next().expect("one square for each piece");
            let state = states.of(square);
            let with_state = |input| (input / 768 * self.attacks.states() + state) * 768 + input % 768;
            f(with_state(own), with_state(theirs));
        });
    }

    fn shorthand(&self) -> String {
        let places = match self.kings {
            None => Chess768.shorthand(),
            Some(kings) => kings.shorthand(),
        };
        match self.attacks {
            Attacks::None => places,
            attacks => format!("{places}x{} ({attacks:?})", attacks.states()),
        }
    }

    fn description(&self) -> String {
        let places = match self.kings {
            None => Chess768.description(),
            Some(kings) => kings.description(),
        };
        format!("{places}, attacks: {:?}", self.attacks)
    }
}
