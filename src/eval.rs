//! Static evaluation: tapered piece-square tables (PeSTO values) plus pawn
//! structure, mobility, rooks on open files, king attack and danger and a bishop-pair
//! bonus. Scores are centipawns from the side to move's view.

use crate::attacks;
use crate::bitboard::BitBoard;
use crate::position::Position;
use crate::types::{Color, Piece, Square};

/// Piece values for exchange evaluation and move ordering.
pub const PIECE_VALUE: [i32; 6] = [100, 320, 330, 500, 950, 20_000];

const MG_VALUE: [i32; 6] = [82, 337, 365, 477, 1025, 0];
const EG_VALUE: [i32; 6] = [94, 281, 297, 512, 936, 0];
const PHASE: [i32; 6] = [0, 1, 1, 2, 4, 0];
const BISHOP_PAIR: (i32, i32) = (25, 45);

// Tables read like a board diagram: the first row is the eighth rank.
#[rustfmt::skip]
const MG: [[i32; 64]; 6] = [
    [
          0,   0,   0,   0,   0,   0,  0,   0,
         98, 134,  61,  95,  68, 126, 34, -11,
         -6,   7,  26,  31,  65,  56, 25, -20,
        -14,  13,   6,  21,  23,  12, 17, -23,
        -27,  -2,  -5,  12,  17,   6, 10, -25,
        -26,  -4,  -4, -10,   3,   3, 33, -12,
        -35,  -1, -20, -23, -15,  24, 38, -22,
          0,   0,   0,   0,   0,   0,  0,   0,
    ],
    [
        -167, -89, -34, -49,  61, -97, -15, -107,
         -73, -41,  72,  36,  23,  62,   7,  -17,
         -47,  60,  37,  65,  84, 129,  73,   44,
          -9,  17,  19,  53,  37,  69,  18,   22,
         -13,   4,  16,  13,  28,  19,  21,   -8,
         -23,  -9,  12,  10,  19,  17,  25,  -16,
         -29, -53, -12,  -3,  -1,  18, -14,  -19,
        -105, -21, -58, -33, -17, -28, -19,  -23,
    ],
    [
        -29,   4, -82, -37, -25, -42,   7,  -8,
        -26,  16, -18, -13,  30,  59,  18, -47,
        -16,  37,  43,  40,  35,  50,  37,  -2,
         -4,   5,  19,  50,  37,  37,   7,  -2,
         -6,  13,  13,  26,  34,  12,  10,   4,
          0,  15,  15,  15,  14,  27,  18,  10,
          4,  15,  16,   0,   7,  21,  33,   1,
        -33,  -3, -14, -21, -13, -12, -39, -21,
    ],
    [
         32,  42,  32,  51, 63,  9,  31,  43,
         27,  32,  58,  62, 80, 67,  26,  44,
         -5,  19,  26,  36, 17, 45,  61,  16,
        -24, -11,   7,  26, 24, 35,  -8, -20,
        -36, -26, -12,  -1,  9, -7,   6, -23,
        -45, -25, -16, -17,  3,  0,  -5, -33,
        -44, -16, -20,  -9, -1, 11,  -6, -71,
        -19, -13,   1,  17, 16,  7, -37, -26,
    ],
    [
        -28,   0,  29,  12,  59,  44,  43,  45,
        -24, -39,  -5,   1, -16,  57,  28,  54,
        -13, -17,   7,   8,  29,  56,  47,  57,
        -27, -27, -16, -16,  -1,  17,  -2,   1,
         -9, -26,  -9, -10,  -2,  -4,   3,  -3,
        -14,   2, -11,  -2,  -5,   2,  14,   5,
        -35,  -8,  11,   2,   8,  15,  -3,   1,
         -1, -18,  -9,  10, -15, -25, -31, -50,
    ],
    [
        -65,  23,  16, -15, -56, -34,   2,  13,
         29,  -1, -20,  -7,  -8,  -4, -38, -29,
         -9,  24,   2, -16, -20,   6,  22, -22,
        -17, -20, -12, -27, -30, -25, -14, -36,
        -49,  -1, -27, -39, -46, -44, -33, -51,
        -14, -14, -22, -46, -44, -30, -15, -27,
          1,   7,  -8, -64, -43, -16,   9,   8,
        -15,  36,  12, -54,   8, -28,  24,  14,
    ],
];

#[rustfmt::skip]
const EG: [[i32; 64]; 6] = [
    [
          0,   0,   0,   0,   0,   0,   0,   0,
        178, 173, 158, 134, 147, 132, 165, 187,
         94, 100,  85,  67,  56,  53,  82,  84,
         32,  24,  13,   5,  -2,   4,  17,  17,
         13,   9,  -3,  -7,  -7,  -8,   3,  -1,
          4,   7,  -6,   1,   0,  -5,  -1,  -8,
         13,   8,   8,  10,  13,   0,   2,  -7,
          0,   0,   0,   0,   0,   0,   0,   0,
    ],
    [
        -58, -38, -13, -28, -31, -27, -63, -99,
        -25,  -8, -25,  -2,  -9, -25, -24, -52,
        -24, -20,  10,   9,  -1,  -9, -19, -41,
        -17,   3,  22,  22,  22,  11,   8, -18,
        -18,  -6,  16,  25,  16,  17,   4, -18,
        -23,  -3,  -1,  15,  10,  -3, -20, -22,
        -42, -20, -10,  -5,  -2, -20, -23, -44,
        -29, -51, -23, -15, -22, -18, -50, -64,
    ],
    [
        -14, -21, -11,  -8, -7,  -9, -17, -24,
         -8,  -4,   7, -12, -3, -13,  -4, -14,
          2,  -8,   0,  -1, -2,   6,   0,   4,
         -3,   9,  12,   9, 14,  10,   3,   2,
         -6,   3,  13,  19,  7,  10,  -3,  -9,
        -12,  -3,   8,  10, 13,   3,  -7, -15,
        -14, -18,  -7,  -1,  4,  -9, -15, -27,
        -23,  -9, -23,  -5, -9, -16,  -5, -17,
    ],
    [
        13, 10, 18, 15, 12,  12,   8,   5,
        11, 13, 13, 11, -3,   3,   8,   3,
         7,  7,  7,  5,  4,  -3,  -5,  -3,
         4,  3, 13,  1,  2,   1,  -1,   2,
         3,  5,  8,  4, -5,  -6,  -8, -11,
        -4,  0, -5, -1, -7, -12,  -8, -16,
        -6, -6,  0,  2, -9,  -9, -11,  -3,
        -9,  2,  3, -1, -5, -13,   4, -20,
    ],
    [
         -9,  22,  22,  27,  27,  19,  10,  20,
        -17,  20,  32,  41,  58,  25,  30,   0,
        -20,   6,   9,  49,  47,  35,  19,   9,
          3,  22,  24,  45,  57,  40,  57,  36,
        -18,  28,  19,  47,  31,  34,  39,  23,
        -16, -27,  15,   6,   9,  17,  10,   5,
        -22, -23, -30, -16, -16, -23, -36, -32,
        -33, -28, -22, -43,  -5, -32, -20, -41,
    ],
    [
        -74, -35, -18, -18, -11,  15,   4, -17,
        -12,  17,  14,  17,  17,  38,  23,  11,
         10,  17,  23,  15,  20,  45,  44,  13,
         -8,  22,  24,  27,  26,  33,  26,   3,
        -18,  -4,  21,  24,  27,  23,   9, -11,
        -19,  -3,  11,  21,  23,  16,   7,  -9,
        -27, -11,   4,  13,  14,   4,  -5, -17,
        -53, -34, -21, -11, -28, -14, -24, -43,
    ],
];

/// Combined (middlegame, endgame) score, indexed by colour, piece and square.
static TABLE: [[[(i32, i32); 64]; 6]; 2] = build_table();

const fn build_table() -> [[[(i32, i32); 64]; 6]; 2] {
    let mut table = [[[(0, 0); 64]; 6]; 2];
    let mut piece = 0;
    while piece < 6 {
        let mut sq = 0;
        while sq < 64 {
            let mg = MG_VALUE[piece] + MG[piece][sq];
            let eg = EG_VALUE[piece] + EG[piece][sq];
            table[Color::White as usize][piece][sq ^ 56] = (mg, eg);
            table[Color::Black as usize][piece][sq] = (mg, eg);
            sq += 1;
        }
        piece += 1;
    }
    table
}

// Extra terms, as (middlegame, endgame) pairs.
/// Passed pawn bonus by rank, from the pawn's own side (index 1 = second rank).
const PASSED: [(i32, i32); 8] =
    [(0, 0), (0, 5), (0, 10), (5, 20), (20, 40), (40, 75), (60, 120), (0, 0)];
const ISOLATED: (i32, i32) = (-8, -12);
const DOUBLED: (i32, i32) = (-8, -20);
/// Mobility per reachable square, and the number of squares worth nothing.
const MOBILITY: [(i32, i32, u32); 4] = [(4, 4, 4), (5, 5, 6), (3, 6, 6), (1, 3, 12)];
const ROOK_OPEN: (i32, i32) = (30, 10);
const ROOK_SEMI_OPEN: (i32, i32) = (12, 8);
/// Weight of each attacked square around the king, by attacking piece.
const KING_ATTACK: [i32; 4] = [2, 2, 3, 5];
// Dangers to a king. The weights were fitted to Stockfish's evaluations of 223,000
// quiet positions from Lichess games. Fitted to the results of the games instead,
// they were about twice as large for some terms and lost matches: people defend worse
// than engines.
/// A file without pawns, when the enemy has a rook or queen.
const KING_FILE_OPEN: (i32, i32) = (-37, -10);
const NEXT_FILE_OPEN: (i32, i32) = (-25, 0);
/// The nearest enemy pawn on a file, by how many ranks it is ahead of the king.
const STORM: [(i32, i32); 5] = [(0, 0), (-21, 0), (-21, 0), (-20, -3), (0, 0)];
/// Such a pawn standing right in front of our own.
const STORM_BLOCKED: (i32, i32) = (25, -15);
/// Each square next to the king that is attacked, and defended only by the king.
const RING_UNDEFENDED: (i32, i32) = (-17, 0);
/// Each square next to the king that is attacked twice.
const RING_TWICE: (i32, i32) = (-22, -5);
/// A square from which a knight, bishop, rook or queen can safely give check.
const SAFE_CHECK: [(i32, i32); 4] = [(-87, -17), (-3, -44), (-45, -17), (-24, -68)];
const TEMPO: (i32, i32) = (10, 5);

/// Penalty for attacks on the king zone, by accumulated attack weight.
#[rustfmt::skip]
const SAFETY: [i32; 64] = [
      0,   0,   1,   2,   3,   5,   7,   9,  12,  15,  18,  22,  26,  30,  35,  39,
     44,  50,  56,  62,  68,  75,  82,  85,  89,  97, 105, 113, 122, 131, 140, 150,
    169, 180, 191, 202, 213, 225, 237, 248, 260, 272, 283, 295, 307, 319, 330, 342,
    354, 366, 377, 389, 401, 412, 424, 436, 448, 459, 471, 483, 494, 500, 500, 500,
];

const ADJACENT_FILES: [BitBoard; 8] = {
    let mut files = [BitBoard::EMPTY; 8];
    let mut file = 0;
    while file < 7 {
        files[file].0 |= BitBoard::file(file + 1).0;
        files[file + 1].0 |= BitBoard::file(file).0;
        file += 1;
    }
    files
};

/// Squares in front of a pawn on its own and the adjacent files: the pawn is
/// passed when no enemy pawn stands there.
static PASSED_MASK: [[BitBoard; 64]; 2] = build_passed_masks();

const fn build_passed_masks() -> [[BitBoard; 64]; 2] {
    let mut masks = [[BitBoard::EMPTY; 64]; 2];
    let mut sq = 0;
    while sq < 64 {
        let (file, rank) = (sq % 8, sq / 8);
        let mut other = 0;
        while other < 64 {
            let (f, r) = (other % 8, other / 8);
            if f + 1 >= file && f <= file + 1 {
                if r > rank {
                    masks[0][sq].0 |= 1 << other;
                }
                if r < rank {
                    masks[1][sq].0 |= 1 << other;
                }
            }
            other += 1;
        }
        sq += 1;
    }
    masks
}

fn distance(a: Square, b: Square) -> i32 {
    a.file().abs_diff(b.file()).max(a.rank().abs_diff(b.rank())) as i32
}

/// The squares one side attacks.
struct Attacked {
    by_pawns_and_pieces: BitBoard,
    /// By at least two of the pawns, the pieces and the king.
    twice: BitBoard,
    /// By knights, bishops, rooks and queens.
    by_piece: [BitBoard; 4],
}

/// (middlegame, endgame) score for the dangers to `color`'s king.
fn king_danger(board: &Position, color: Color, ours: &Attacked, theirs: &Attacked) -> (i32, i32) {
    let them = !color;
    let king = board.king(color);
    let occ = board.occupied();
    let (mut mg, mut eg) = (0, 0);
    let mut add = |(m, e): (i32, i32), n: i32| {
        mg += m * n;
        eg += e * n;
    };

    let our_pawns = board.colored_pieces(color, Piece::Pawn);
    let their_pawns = board.colored_pieces(them, Piece::Pawn);
    let heavy = board.colors(them) & (board.pieces(Piece::Rook) | board.pieces(Piece::Queen));
    let ahead = |sq: Square| match color {
        Color::White => sq.rank() as i32 - king.rank() as i32,
        Color::Black => king.rank() as i32 - sq.rank() as i32,
    };
    // The king's file and those next to it, or the three nearest at the edge.
    let middle = king.file().clamp(1, 6);
    for file in middle - 1..=middle + 1 {
        let (our_file, their_file) = (our_pawns & BitBoard::file(file), their_pawns & BitBoard::file(file));
        if !heavy.is_empty() && (our_file | their_file).is_empty() {
            add(if file == king.file() { KING_FILE_OPEN } else { NEXT_FILE_OPEN }, 1);
        }
        if let Some(distance @ 1..=4) = their_file.map(ahead).filter(|&n| n > 0).min() {
            add(STORM[distance as usize], 1);
            if our_file.map(ahead).filter(|&n| n > 0).min() == Some(distance - 1) {
                add(STORM_BLOCKED, 1);
            }
        }
    }

    let ring = attacks::king(king);
    let undefended = !ours.by_pawns_and_pieces;
    let attacked = theirs.by_pawns_and_pieces | attacks::king(board.king(them));
    add(RING_UNDEFENDED, (ring & attacked & undefended).len() as i32);
    add(RING_TWICE, (ring & theirs.twice).len() as i32);
    // Squares from which they can check without being captured.
    let safe = !board.colors(them) & undefended & (!ring | theirs.twice);
    let (diagonal, straight) = (attacks::bishop(king, occ), attacks::rook(king, occ));
    let from = [attacks::knight(king), diagonal, straight, diagonal | straight];
    for i in 0..4 {
        add(SAFE_CHECK[i], !(from[i] & theirs.by_piece[i] & safe).is_empty() as i32);
    }
    (mg, eg)
}

/// (middlegame, endgame) score of `color`'s pieces, beyond the tables, and the
/// squares they attack.
fn terms(board: &Position, color: Color) -> ((i32, i32), Attacked) {
    let them = !color;
    let occ = board.occupied();
    let ours = board.colors(color);
    let our_pawns = board.colored_pieces(color, Piece::Pawn);
    let their_pawns = board.colored_pieces(them, Piece::Pawn);
    let our_king = board.king(color);
    let their_king = board.king(them);
    let (mut mg, mut eg) = (0, 0);
    let mut add = |(m, e): (i32, i32), n: i32| {
        mg += m * n;
        eg += e * n;
    };

    // Pawn structure.
    for sq in our_pawns {
        let file = sq.file();
        let rank = if color == Color::White { sq.rank() } else { 7 - sq.rank() };
        if (our_pawns & ADJACENT_FILES[file]).is_empty() {
            add(ISOLATED, 1);
        }
        if (PASSED_MASK[color as usize][sq.index()] & their_pawns).is_empty() {
            let (mut m, mut e) = PASSED[rank];
            let stop = Square::from_index(if color == Color::White { sq.index() + 8 } else { sq.index() - 8 });
            if occ.has(stop) {
                m /= 2;
                e /= 2;
            }
            // In the endgame the kings' distance to the pawn's path decides a lot.
            e += (distance(their_king, stop) * 5 - distance(our_king, stop) * 2) * rank as i32 / 2;
            add((m, e), 1);
        }
    }
    for file in 0..8 {
        let n = (our_pawns & BitBoard::file(file)).len() as i32;
        if n > 1 {
            add(DOUBLED, n - 1);
        }
    }

    // Mobility, rooks on open files and attacks on the enemy king.
    let safe = !ours & !attacks::pawns(them, their_pawns);
    let zone = attacks::king(their_king) | BitBoard::from_square(their_king);
    let (mut attack, mut attackers) = (0, 0);
    let by_pawns = attacks::pawns(color, our_pawns);
    let by_king = attacks::king(our_king);
    let mut attacked = Attacked {
        by_pawns_and_pieces: by_pawns,
        twice: by_pawns & by_king,
        by_piece: [BitBoard::EMPTY; 4],
    };
    for (i, piece) in [Piece::Knight, Piece::Bishop, Piece::Rook, Piece::Queen].into_iter().enumerate() {
        for sq in board.colored_pieces(color, piece) {
            let moves = match piece {
                Piece::Knight => attacks::knight(sq),
                Piece::Bishop => attacks::bishop(sq, occ),
                Piece::Rook => attacks::rook(sq, occ),
                _ => attacks::bishop(sq, occ) | attacks::rook(sq, occ),
            };
            attacked.twice |= (attacked.by_pawns_and_pieces | by_king) & moves;
            attacked.by_pawns_and_pieces |= moves;
            attacked.by_piece[i] |= moves;
            let (m, e, free) = MOBILITY[i];
            add((m, e), (moves & safe).len() as i32 - free as i32);
            let hits = (moves & zone).len() as i32;
            if hits > 0 {
                attackers += 1;
                attack += KING_ATTACK[i] * hits;
            }
            if piece == Piece::Rook {
                let file = BitBoard::file(sq.file());
                if (file & our_pawns).is_empty() {
                    add(if (file & their_pawns).is_empty() { ROOK_OPEN } else { ROOK_SEMI_OPEN }, 1);
                }
            }
        }
    }
    // One attacker alone is rarely dangerous.
    if attackers >= 2 && !board.colored_pieces(color, Piece::Queen).is_empty() {
        mg += SAFETY[attack.min(63) as usize];
    }
    ((mg, eg), attacked)
}

pub fn evaluate(board: &Position) -> i32 {
    let us = board.side_to_move();
    let (mut mg, mut eg, mut phase) = (TEMPO.0, TEMPO.1, 0);
    for color in [Color::White, Color::Black] {
        let sign = if color == us { 1 } else { -1 };
        for piece in Piece::ALL {
            let pieces = board.colored_pieces(color, piece);
            phase += PHASE[piece as usize] * pieces.len() as i32;
            for sq in pieces {
                let (m, e) = TABLE[color as usize][piece as usize][sq.index()];
                mg += sign * m;
                eg += sign * e;
            }
        }
        if board.colored_pieces(color, Piece::Bishop).len() >= 2 {
            mg += sign * BISHOP_PAIR.0;
            eg += sign * BISHOP_PAIR.1;
        }
    }
    let (white, white_attacks) = terms(board, Color::White);
    let (black, black_attacks) = terms(board, Color::Black);
    let white_king = king_danger(board, Color::White, &white_attacks, &black_attacks);
    let black_king = king_danger(board, Color::Black, &black_attacks, &white_attacks);
    let sign = if us == Color::White { 1 } else { -1 };
    mg += sign * (white.0 + white_king.0 - black.0 - black_king.0);
    eg += sign * (white.1 + white_king.1 - black.1 - black_king.1);
    let phase = phase.min(24);
    (mg * phase + eg * (24 - phase)) / 24
}

/// True when neither side can possibly mate: bare kings, or one minor piece.
pub fn insufficient_material(board: &Position) -> bool {
    let minors = board.pieces(Piece::Knight) | board.pieces(Piece::Bishop);
    board.occupied().len() <= 3
        && (board.occupied() ^ board.pieces(Piece::King) ^ minors).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symmetric_positions_are_balanced() {
        // Only the side to move's tempo bonus.
        assert_eq!(evaluate(&Position::default()), TEMPO.0);
        let flipped: Position = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 1".parse().unwrap();
        assert_eq!(evaluate(&flipped), TEMPO.0);
        let w: Position = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1".parse().unwrap();
        let b: Position = "4k3/4p3/8/8/8/8/8/4K3 b - - 0 1".parse().unwrap();
        assert_eq!(evaluate(&w), evaluate(&b));
        assert!(evaluate(&w) > 0);
    }

    #[test]
    fn rewards_passed_pawns_and_punishes_weak_ones() {
        let eval = |fen: &str| evaluate(&fen.parse().unwrap());
        // A passed pawn beats a pawn blocked by an enemy pawn on the next file.
        assert!(eval("4k3/8/8/8/3P4/8/8/4K3 w - - 0 1") > eval("4k3/8/2p5/8/3P4/8/8/4K3 w - - 0 1") + 100);
        // Doubled pawns are worth less than two healthy ones.
        assert!(eval("4k3/8/8/8/8/3P4/3P4/4K3 w - - 0 1") < eval("4k3/8/8/8/8/8/3PP3/4K3 w - - 0 1"));
    }

    #[test]
    fn sees_dangers_to_a_king() {
        let danger = |fen: &str| {
            let board = fen.parse().unwrap();
            let [white, black] = [Color::White, Color::Black].map(|color| terms(&board, color).1);
            king_danger(&board, Color::White, &white, &black).0
        };
        let calm = danger("3qk3/6pp/8/8/8/8/5PPP/6K1 w - - 0 1");
        assert_eq!(calm, SAFE_CHECK[3].0);
        // The rooks guard d1, the only square for a check.
        assert_eq!(danger("3qk3/6pp/8/8/8/8/5PPP/2RR2K1 w - - 0 1"), 0);
        // No pawns on the g file, so the queen can check on g5.
        assert_eq!(danger("3qk3/7p/8/8/8/8/5P1P/2RR2K1 w - - 0 1"), KING_FILE_OPEN.0 + SAFE_CHECK[3].0);
        // A pawn storm, and the same pawn stopped by ours.
        assert_eq!(danger("4k3/8/8/8/7p/8/5PP1/6K1 w - - 0 1"), STORM[3].0);
        assert_eq!(danger("4k3/8/8/8/7p/7P/5PP1/6K1 w - - 0 1"), STORM[3].0 + STORM_BLOCKED.0);
    }

    /// The same position with colours swapped and the board flipped.
    fn mirror(fen: &str) -> String {
        let f: Vec<&str> = fen.split(' ').collect();
        let swap = |t: &str| -> String {
            t.chars().map(|c| if c.is_uppercase() { c.to_ascii_lowercase() } else { c.to_ascii_uppercase() }).collect()
        };
        let board: Vec<&str> = f[0].split('/').rev().collect();
        let side = if f[1] == "w" { "b" } else { "w" };
        let castling = if f[2] == "-" { "-".to_string() } else {
            let c = swap(f[2]);
            let mut v: Vec<char> = c.chars().collect();
            v.sort_by_key(|c| (c.is_lowercase(), "KQkq".find(c.to_ascii_uppercase()).unwrap_or(0)));
            v.into_iter().collect()
        };
        let ep = if f[3] == "-" { "-".to_string() } else {
            format!("{}{}", &f[3][..1], if &f[3][1..] == "3" { "6" } else { "3" })
        };
        format!("{} {side} {castling} {ep} {} {}", swap(&board.join("/")), f[4], f[5])
    }

    #[test]
    fn mirrored_positions_score_the_same() {
        for line in include_str!("../puzzles/lichess.csv").lines().skip(1) {
            let fen = line.split(',').nth(1).unwrap();
            let a: Position = fen.parse().unwrap();
            let b: Position = mirror(fen).parse().unwrap_or_else(|e| panic!("{fen}: {e:?}"));
            assert_eq!(evaluate(&a), evaluate(&b), "{fen}");
        }
    }

    #[test]
    fn detects_dead_draws() {
        let draw = |fen: &str| insufficient_material(&fen.parse().unwrap());
        assert!(draw("4k3/8/8/8/8/8/8/4K3 w - - 0 1"));
        assert!(draw("4k3/8/8/8/8/8/8/4KB2 w - - 0 1"));
        assert!(!draw("4k3/8/8/8/8/8/4P3/4K3 w - - 0 1"));
        assert!(!draw("4k3/8/8/8/8/8/8/R3K3 w - - 0 1"));
    }
}
