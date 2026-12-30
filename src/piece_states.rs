//! What the inputs of the network can tell about a piece besides where it stands: whether the
//! other side attacks it, and whether its own side defends it. The trainer includes this file
//! too, so both always mean the same.
//!
//! A piece attacks and defends the squares up to and including the first piece in each
//! direction, also if it is pinned.

use crate::attacks;
use crate::bitboard::BitBoard;
use crate::types::{Color, Square};

/// What the inputs tell. A piece has other weights in each state, and state 0 is always the one
/// for nothing special.
// No network in the engine uses the others yet.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attacks {
    /// Nothing: all pieces are in state 0.
    None,
    /// 1 if attacked.
    Attacked,
    /// 1 if attacked and not defended.
    Hanging,
    /// 1 if defended, and 2 more if attacked.
    Both,
}

impl Attacks {
    /// The number of states.
    pub const fn states(self) -> usize {
        match self {
            Attacks::None => 1,
            Attacks::Attacked | Attacks::Hanging => 2,
            Attacks::Both => 4,
        }
    }
}

/// The states of all pieces of a position, as numbers of two bits: the squares with the low bit,
/// and those with the high bit.
#[derive(Clone, Copy)]
pub struct States {
    low: BitBoard,
    high: BitBoard,
}

impl States {
    pub const EMPTY: States = States { low: BitBoard::EMPTY, high: BitBoard::EMPTY };

    /// From the pieces of White and Black, and those of each kind.
    pub fn new(attacks: Attacks, colors: &[BitBoard; 2], pieces: &[BitBoard; 6]) -> States {
        if attacks == Attacks::None {
            return States::EMPTY;
        }
        let [white, black] = *colors;
        let [by_white, by_black] = [Color::White, Color::Black]
            .map(|color| attacks::by_color(color, colors[color as usize], pieces, white | black));
        let attacked = white & by_black | black & by_white;
        let defended = white & by_white | black & by_black;
        match attacks {
            Attacks::None => States::EMPTY,
            Attacks::Attacked => States { low: attacked, high: BitBoard::EMPTY },
            Attacks::Hanging => States { low: attacked & !defended, high: BitBoard::EMPTY },
            Attacks::Both => States { low: defended, high: attacked },
        }
    }

    /// The squares where the state differs.
    pub fn changed_squares(self, other: States) -> BitBoard {
        (self.low ^ other.low) | (self.high ^ other.high)
    }

    /// The state of the piece on a square.
    pub fn of(self, sq: Square) -> usize {
        2 * self.high.has(sq) as usize + self.low.has(sq) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pinned knight on e2 defends f4, and the rook on a1 does not reach a7 through a2.
    #[test]
    fn pins_and_blocked_lines() {
        // r6k/p3r3/2n4b/1P6/5P2/8/P3N3/R3K3, with the numbers of `Attacks::Both`.
        let expected = [
            ("a1", 0), ("a2", 1), ("b5", 0), ("e1", 1), ("e2", 3), ("f4", 3),
            ("a7", 1), ("a8", 0), ("c6", 2), ("e7", 1), ("h6", 0), ("h8", 1),
        ];
        let set = |squares: &str| {
            squares.split(' ').fold(BitBoard::EMPTY, |set, sq| set | BitBoard::from_square(sq.parse().unwrap()))
        };
        let colors = [set("a1 a2 b5 e1 e2 f4"), set("a7 a8 c6 e7 h6 h8")];
        let pieces = ["a2 b5 f4 a7", "e2 c6", "h6", "a1 a8 e7", "", "e1 h8"]
            .map(|squares| if squares.is_empty() { BitBoard::EMPTY } else { set(squares) });
        for (square, state) in expected {
            let sq = square.parse().unwrap();
            for (attacks, state) in [
                (Attacks::None, 0),
                (Attacks::Attacked, state / 2),
                (Attacks::Hanging, (state == 2) as usize),
                (Attacks::Both, state),
            ] {
                assert_eq!(States::new(attacks, &colors, &pieces).of(sq), state, "{attacks:?}: {square}");
            }
        }
    }
}
