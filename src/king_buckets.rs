//! The areas of the board for the own king ("king buckets"), each with input weights of its
//! own. The trainer includes this file too, so both always use the same areas.

/// The area of each square, as the side of the king sees it: the first row is its own back
/// rank, from the a-file to the d-file. With the king on files e to h, the board is mirrored
/// first, so e1 counts as d1, and g1 as b1. The areas count from 0 without gaps.
///
/// In 150,000 positions from own games, the king stood in area 0 in 33% (castled), 1 in 6%,
/// 2 in 16% (not moved yet), 3 in 13%, 4 in 9% and 5 in 23% (mostly endgames).
///
/// A network fits only the areas it was trained with: after a change here, train it again, and
/// give both tests `made_up_network` the new scores.
#[rustfmt::skip]
pub const LAYOUT: [usize; 32] = [
    0, 0, 1, 2,
    3, 3, 4, 4,
    5, 5, 5, 5,
    5, 5, 5, 5,
    5, 5, 5, 5,
    5, 5, 5, 5,
    5, 5, 5, 5,
    5, 5, 5, 5,
];

/// The number of areas.
pub const COUNT: usize = {
    let (mut largest, mut i) = (0, 0);
    while i < LAYOUT.len() {
        if LAYOUT[i] > largest {
            largest = LAYOUT[i];
        }
        i += 1;
    }
    largest + 1
};
