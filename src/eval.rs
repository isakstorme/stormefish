//! Static evaluation: tapered piece-square tables (PeSTO values) plus pawn
//! structure, mobility, rooks on open files, king safety and a bishop-pair
//! bonus. Scores are centipawns from the side to move's view.

use cozy_chess::{
    BitBoard, Board, Color, File, Piece, Rank, Square, get_bishop_moves, get_king_moves,
    get_knight_moves, get_rook_moves,
};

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
const TEMPO: (i32, i32) = (10, 5);

/// Penalty for attacks on the king zone, by accumulated attack weight.
#[rustfmt::skip]
const SAFETY: [i32; 64] = [
      0,   0,   1,   2,   3,   5,   7,   9,  12,  15,  18,  22,  26,  30,  35,  39,
     44,  50,  56,  62,  68,  75,  82,  85,  89,  97, 105, 113, 122, 131, 140, 150,
    169, 180, 191, 202, 213, 225, 237, 248, 260, 272, 283, 295, 307, 319, 330, 342,
    354, 366, 377, 389, 401, 412, 424, 436, 448, 459, 471, 483, 494, 500, 500, 500,
];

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

fn pawn_attacks(pawns: BitBoard, color: Color) -> BitBoard {
    let p = pawns.0;
    let (not_a, not_h) = (!File::A.bitboard().0, !File::H.bitboard().0);
    BitBoard(match color {
        Color::White => ((p & not_a) << 7) | ((p & not_h) << 9),
        Color::Black => ((p & not_a) >> 9) | ((p & not_h) >> 7),
    })
}

fn distance(a: Square, b: Square) -> i32 {
    let df = (a.file() as i32 - b.file() as i32).abs();
    let dr = (a.rank() as i32 - b.rank() as i32).abs();
    df.max(dr)
}

/// (middlegame, endgame) score of `color`'s pieces, beyond the tables.
fn terms(board: &Board, color: Color) -> (i32, i32) {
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
        let rank = sq.rank().relative_to(color) as usize;
        if (our_pawns & file.adjacent()).is_empty() {
            add(ISOLATED, 1);
        }
        if PASSED_MASK[color as usize][sq as usize].is_disjoint(their_pawns) {
            let (mut m, mut e) = PASSED[rank];
            let stop = sq.offset(0, if color == Color::White { 1 } else { -1 });
            if occ.has(stop) {
                m /= 2;
                e /= 2;
            }
            // In the endgame the kings' distance to the pawn's path decides a lot.
            e += (distance(their_king, stop) * 5 - distance(our_king, stop) * 2) * rank as i32 / 2;
            add((m, e), 1);
        }
    }
    for file in File::ALL {
        let n = (our_pawns & file.bitboard()).len() as i32;
        if n > 1 {
            add(DOUBLED, n - 1);
        }
    }

    // Mobility, rooks on open files and attacks on the enemy king.
    let safe = !ours & !pawn_attacks(their_pawns, them);
    let zone = get_king_moves(their_king) | their_king.bitboard();
    let (mut attack, mut attackers) = (0, 0);
    for (i, piece) in [Piece::Knight, Piece::Bishop, Piece::Rook, Piece::Queen].into_iter().enumerate() {
        for sq in board.colored_pieces(color, piece) {
            let moves = match piece {
                Piece::Knight => get_knight_moves(sq),
                Piece::Bishop => get_bishop_moves(sq, occ),
                Piece::Rook => get_rook_moves(sq, occ),
                _ => get_bishop_moves(sq, occ) | get_rook_moves(sq, occ),
            };
            let (m, e, free) = MOBILITY[i];
            add((m, e), (moves & safe).len() as i32 - free as i32);
            let hits = (moves & zone).len() as i32;
            if hits > 0 {
                attackers += 1;
                attack += KING_ATTACK[i] * hits;
            }
            if piece == Piece::Rook {
                let file = sq.file().bitboard();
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
    (mg, eg)
}

pub fn evaluate(board: &Board) -> i32 {
    let us = board.side_to_move();
    let (mut mg, mut eg, mut phase) = (TEMPO.0, TEMPO.1, 0);
    for color in Color::ALL {
        let sign = if color == us { 1 } else { -1 };
        for piece in Piece::ALL {
            let pieces = board.colored_pieces(color, piece);
            phase += PHASE[piece as usize] * pieces.len() as i32;
            for sq in pieces {
                let (m, e) = TABLE[color as usize][piece as usize][sq as usize];
                mg += sign * m;
                eg += sign * e;
            }
        }
        if board.colored_pieces(color, Piece::Bishop).len() >= 2 {
            mg += sign * BISHOP_PAIR.0;
            eg += sign * BISHOP_PAIR.1;
        }
        let (m, e) = terms(board, color);
        mg += sign * m;
        eg += sign * e;
    }
    let phase = phase.min(24);
    (mg * phase + eg * (24 - phase)) / 24
}

/// True when neither side can possibly mate: bare kings, or one minor piece.
pub fn insufficient_material(board: &Board) -> bool {
    let minors = board.pieces(Piece::Knight) | board.pieces(Piece::Bishop);
    board.occupied().len() <= 3
        && (board.occupied() ^ board.pieces(Piece::King) ^ minors).is_empty()
}

/// Target square of a possible en passant capture.
pub fn ep_square(board: &Board) -> Option<Square> {

    board
        .en_passant()
        .map(|f| Square::new(f, Rank::Sixth.relative_to(board.side_to_move())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symmetric_positions_are_balanced() {
        // Only the side to move's tempo bonus.
        assert_eq!(evaluate(&Board::default()), TEMPO.0);
        let flipped: Board = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 1".parse().unwrap();
        assert_eq!(evaluate(&flipped), TEMPO.0);
        let w: Board = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1".parse().unwrap();
        let b: Board = "4k3/4p3/8/8/8/8/8/4K3 b - - 0 1".parse().unwrap();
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
            let a: Board = fen.parse().unwrap();
            let b: Board = mirror(fen).parse().unwrap_or_else(|e| panic!("{fen}: {e:?}"));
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
