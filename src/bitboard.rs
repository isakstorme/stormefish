//! A set of squares as a 64-bit number: bit 0 is a1, bit 63 is h8.

use std::fmt;
use std::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign, BitXor, BitXorAssign, Not};

use crate::types::Square;

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct BitBoard(pub u64);

impl BitBoard {
    pub const EMPTY: BitBoard = BitBoard(0);

    pub const fn from_square(sq: Square) -> BitBoard {
        BitBoard(1 << sq.index())
    }

    /// All squares on a rank, counted from 0.
    pub const fn rank(rank: usize) -> BitBoard {
        BitBoard(0xff << (8 * rank))
    }

    /// All squares on a file, counted from 0.
    pub const fn file(file: usize) -> BitBoard {
        BitBoard(0x0101_0101_0101_0101 << file)
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn len(self) -> usize {
        self.0.count_ones() as usize
    }

    pub const fn has(self, sq: Square) -> bool {
        self.0 >> sq.index() & 1 != 0
    }

    /// The lowest square of the set.
    pub const fn first(self) -> Option<Square> {
        if self.0 == 0 { None } else { Some(Square::from_index(self.0.trailing_zeros() as usize)) }
    }
}

/// Takes the squares out one by one, from a1 to h8.
impl Iterator for BitBoard {
    type Item = Square;

    fn next(&mut self) -> Option<Square> {
        let sq = self.first()?;
        self.0 &= self.0 - 1;
        Some(sq)
    }
}

impl Not for BitBoard {
    type Output = BitBoard;

    fn not(self) -> BitBoard {
        BitBoard(!self.0)
    }
}

macro_rules! operators {
    ($($op:ident $method:ident $assign:ident $assign_method:ident;)*) => {$(
        impl $op for BitBoard {
            type Output = BitBoard;

            fn $method(self, other: BitBoard) -> BitBoard {
                BitBoard(self.0.$method(other.0))
            }
        }

        impl $assign for BitBoard {
            fn $assign_method(&mut self, other: BitBoard) {
                self.0.$assign_method(other.0);
            }
        }
    )*};
}

operators! {
    BitAnd bitand BitAndAssign bitand_assign;
    BitOr bitor BitOrAssign bitor_assign;
    BitXor bitxor BitXorAssign bitxor_assign;
}

/// Draws the set as a board, with the eighth rank on top.
impl fmt::Debug for BitBoard {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for rank in (0..8).rev() {
            writeln!(f)?;
            for file in 0..8 {
                write!(f, "{} ", if self.has(Square::new(file, rank)) { 'X' } else { '.' })?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iterates_over_its_squares() {
        let corners = BitBoard(0x8100_0000_0000_0081);
        assert_eq!(corners.len(), 4);
        let squares: Vec<String> = corners.map(|sq| sq.to_string()).collect();
        assert_eq!(squares, ["a1", "h1", "a8", "h8"]);
        assert_eq!(BitBoard::rank(1) & BitBoard::file(4), BitBoard::from_square(Square::new(4, 1)));
    }
}
