//! The basic words of chess: colours, pieces, squares and moves.

use std::fmt;
use std::ops::{Not, Range};
use std::str::FromStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Color {
    White,
    Black,
}

impl Not for Color {
    type Output = Color;

    fn not(self) -> Color {
        match self {
            Color::White => Color::Black,
            Color::Black => Color::White,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Piece {
    Pawn,
    Knight,
    Bishop,
    Rook,
    Queen,
    King,
}

impl Piece {
    pub const ALL: [Piece; 6] =
        [Piece::Pawn, Piece::Knight, Piece::Bishop, Piece::Rook, Piece::Queen, Piece::King];
    /// What a pawn can become.
    pub const PROMOTIONS: [Piece; 4] = [Piece::Queen, Piece::Rook, Piece::Bishop, Piece::Knight];

    /// The lower-case letter used in FEN and in UCI promotions.
    pub fn letter(self) -> char {
        ['p', 'n', 'b', 'r', 'q', 'k'][self as usize]
    }

    pub fn from_letter(letter: char) -> Option<Piece> {
        Piece::ALL.into_iter().find(|p| p.letter() == letter)
    }
}

/// A square, numbered from a1 = 0 along the ranks to h8 = 63.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Square(u8);

impl Square {
    /// `file` and `rank` count from 0: `new(4, 0)` is e1.
    pub const fn new(file: usize, rank: usize) -> Square {
        assert!(file < 8 && rank < 8);
        Square((rank * 8 + file) as u8)
    }

    pub const fn from_index(index: usize) -> Square {
        assert!(index < 64);
        Square(index as u8)
    }

    /// Always below 64; the mask lets the compiler see that.
    pub const fn index(self) -> usize {
        (self.0 & 63) as usize
    }

    pub const fn file(self) -> usize {
        self.index() % 8
    }

    pub const fn rank(self) -> usize {
        self.index() / 8
    }
}

impl fmt::Display for Square {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}{}", (b'a' + self.file() as u8) as char, self.rank() + 1)
    }
}

impl fmt::Debug for Square {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{self}")
    }
}

impl FromStr for Square {
    type Err = String;

    fn from_str(text: &str) -> Result<Square, String> {
        match text.as_bytes() {
            &[file @ b'a'..=b'h', rank @ b'1'..=b'8'] => {
                Ok(Square::new((file - b'a') as usize, (rank - b'1') as usize))
            }
            _ => Err(format!("invalid square {text:?}")),
        }
    }
}

/// A move from one square to another. Castling is the king's two-square move, as
/// in UCI: e1g1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Move {
    pub from: Square,
    pub to: Square,
    pub promotion: Option<Piece>,
}

impl fmt::Display for Move {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}{}", self.from, self.to)?;
        self.promotion.map_or(Ok(()), |p| write!(f, "{}", p.letter()))
    }
}

impl FromStr for Move {
    type Err = String;

    fn from_str(text: &str) -> Result<Move, String> {
        let error = || format!("invalid move {text:?}");
        let square = |range: Range<usize>| text.get(range).ok_or_else(error)?.parse::<Square>().map_err(|_| error());
        let promotion = match text.get(4..) {
            Some("") => None,
            Some(letter) => Some(
                Piece::PROMOTIONS
                    .into_iter()
                    .find(|p| letter.len() == 1 && letter.starts_with(p.letter()))
                    .ok_or_else(error)?,
            ),
            None => return Err(error()),
        };
        Ok(Move { from: square(0..2)?, to: square(2..4)?, promotion })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_survive_text() {
        for text in ["e2e4", "e1g1", "a7a8q", "h2h1n"] {
            assert_eq!(text.parse::<Move>().unwrap().to_string(), text);
        }
        for text in ["", "e2", "e2e9", "i2e4", "e7e8k", "e7e8qq", "é2e4", "0000"] {
            assert!(text.parse::<Move>().is_err(), "{text}");
        }
    }
}
