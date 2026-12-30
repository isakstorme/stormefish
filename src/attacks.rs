//! Which squares a piece attacks from a given square.
//!
//! Pawns, knights and kings have one fixed answer per square. For bishops and
//! rooks it depends on the pieces in the way, and magic bitboards turn those
//! into a table index: keep only the squares that can block (`mask`), multiply
//! by a number found by trial and error (`magic`), and the top bits are different
//! for every set of blockers that gives different attacks.
//!
//! All tables are computed by the compiler.

use crate::bitboard::BitBoard;
use crate::types::{Color, Piece, Square};

const ROOK_STEPS: [(i32, i32); 4] = [(0, 1), (0, -1), (1, 0), (-1, 0)];
const BISHOP_STEPS: [(i32, i32); 4] = [(1, 1), (1, -1), (-1, 1), (-1, -1)];
const KNIGHT_STEPS: [(i32, i32); 8] =
    [(1, 2), (2, 1), (2, -1), (1, -2), (-1, -2), (-2, -1), (-2, 1), (-1, 2)];
const KING_STEPS: [(i32, i32); 8] =
    [(0, 1), (1, 1), (1, 0), (1, -1), (0, -1), (-1, -1), (-1, 0), (-1, 1)];

static KNIGHT: [BitBoard; 64] = step_table(&KNIGHT_STEPS);
static KING: [BitBoard; 64] = step_table(&KING_STEPS);
static PAWN: [[BitBoard; 64]; 2] =
    [step_table(&[(-1, 1), (1, 1)]), step_table(&[(-1, -1), (1, -1)])];

static DIAGONALS: [BitBoard; 64] = empty_board_table(&BISHOP_STEPS);
static STRAIGHTS: [BitBoard; 64] = empty_board_table(&ROOK_STEPS);

/// Squares attacked by a pawn of this colour.
pub fn pawn(color: Color, sq: Square) -> BitBoard {
    PAWN[color as usize][sq.index()]
}

/// Squares attacked by a set of pawns of this colour.
pub fn pawns(color: Color, pawns: BitBoard) -> BitBoard {
    let left = pawns.0 & !BitBoard::file(0).0;
    let right = pawns.0 & !BitBoard::file(7).0;
    BitBoard(match color {
        Color::White => left << 7 | right << 9,
        Color::Black => left >> 9 | right >> 7,
    })
}

pub fn knight(sq: Square) -> BitBoard {
    KNIGHT[sq.index()]
}

pub fn king(sq: Square) -> BitBoard {
    KING[sq.index()]
}

/// Squares a bishop attacks, up to and including the first piece in each
/// direction.
pub fn bishop(sq: Square, occupied: BitBoard) -> BitBoard {
    SLIDING[TABLES.bishop[sq.index()].index(occupied)]
}

/// Squares a rook attacks, up to and including the first piece in each direction.
pub fn rook(sq: Square, occupied: BitBoard) -> BitBoard {
    SLIDING[TABLES.rook[sq.index()].index(occupied)]
}

/// Every square attacked by the pieces of one colour, `own`, given all pieces of each kind and
/// the occupied squares.
pub fn by_color(color: Color, own: BitBoard, pieces: &[BitBoard; 6], occupied: BitBoard) -> BitBoard {
    let of = |piece: Piece| own & pieces[piece as usize];
    let mut attacked = pawns(color, of(Piece::Pawn));
    for sq in of(Piece::King) {
        attacked |= king(sq);
    }
    for sq in of(Piece::Knight) {
        attacked |= knight(sq);
    }
    for sq in of(Piece::Bishop) | of(Piece::Queen) {
        attacked |= bishop(sq, occupied);
    }
    for sq in of(Piece::Rook) | of(Piece::Queen) {
        attacked |= rook(sq, occupied);
    }
    attacked
}

/// The diagonals through a square: a bishop's attacks on an empty board.
pub fn diagonals(sq: Square) -> BitBoard {
    DIAGONALS[sq.index()]
}

/// The file and rank through a square: a rook's attacks on an empty board.
pub fn straights(sq: Square) -> BitBoard {
    STRAIGHTS[sq.index()]
}

/// The squares strictly between two squares on one line, otherwise none.
pub fn between(a: Square, b: Square) -> BitBoard {
    LINES.0[a.index()][b.index()]
}

/// The whole line through two squares, edge to edge, or none if they share none.
pub fn line(a: Square, b: Square) -> BitBoard {
    LINES.1[a.index()][b.index()]
}

/// The square `step` away, if it is on the board.
const fn offset(sq: Square, step: (i32, i32)) -> Option<Square> {
    let (file, rank) = (sq.file() as i32 + step.0, sq.rank() as i32 + step.1);
    if file < 0 || file > 7 || rank < 0 || rank > 7 {
        return None;
    }
    Some(Square::new(file as usize, rank as usize))
}

const fn step_table<const N: usize>(steps: &[(i32, i32); N]) -> [BitBoard; 64] {
    let mut table = [BitBoard::EMPTY; 64];
    let mut from = 0;
    while from < 64 {
        let mut i = 0;
        while i < N {
            if let Some(to) = offset(Square::from_index(from), steps[i]) {
                table[from].0 |= BitBoard::from_square(to).0;
            }
            i += 1;
        }
        from += 1;
    }
    table
}

/// Walks in one direction up to and including the first occupied square.
const fn ray(from: Square, step: (i32, i32), occupied: BitBoard) -> BitBoard {
    let mut set = 0;
    let mut sq = from;
    while let Some(next) = offset(sq, step) {
        set |= BitBoard::from_square(next).0;
        if occupied.has(next) {
            break;
        }
        sq = next;
    }
    BitBoard(set)
}

const fn empty_board_table(steps: &[(i32, i32); 4]) -> [BitBoard; 64] {
    let mut table = [BitBoard::EMPTY; 64];
    let mut i = 0;
    while i < 256 {
        table[i / 4].0 |= ray(Square::from_index(i / 4), steps[i % 4], BitBoard::EMPTY).0;
        i += 1;
    }
    table
}

/// The squares where a piece can block. The last square of each direction is left
/// out: a piece there blocks nothing behind it.
const fn blocker_mask(from: Square, steps: &[(i32, i32); 4]) -> BitBoard {
    let mut mask = 0;
    let mut i = 0;
    while i < 4 {
        let mut sq = from;
        while let Some(next) = offset(sq, steps[i]) {
            if offset(next, steps[i]).is_some() {
                mask |= BitBoard::from_square(next).0;
            }
            sq = next;
        }
        i += 1;
    }
    BitBoard(mask)
}

#[derive(Clone, Copy)]
struct Entry {
    mask: BitBoard,
    magic: u64,
    shift: u32,
    /// Where this square's part of `SLIDING` starts.
    start: usize,
}

impl Entry {
    const fn index(&self, occupied: BitBoard) -> usize {
        self.start + ((occupied.0 & self.mask.0).wrapping_mul(self.magic) >> self.shift) as usize
    }
}

struct Tables {
    bishop: [Entry; 64],
    rook: [Entry; 64],
}

/// One entry per square and set of blockers: 5,248 for bishops, 102,400 for rooks.
const SLIDING_LEN: usize = 5_248 + 102_400;

static TABLES: Tables = {
    let (bishop, end) = entries(&BISHOP_STEPS, &BISHOP_MAGICS, 0);
    let (rook, end) = entries(&ROOK_STEPS, &ROOK_MAGICS, end);
    assert!(end == SLIDING_LEN);
    Tables { bishop, rook }
};

const fn entries(steps: &[(i32, i32); 4], magics: &[u64; 64], start: usize) -> ([Entry; 64], usize) {
    let mut table = [Entry { mask: BitBoard::EMPTY, magic: 0, shift: 0, start: 0 }; 64];
    let mut start = start;
    let mut i = 0;
    while i < 64 {
        let mask = blocker_mask(Square::from_index(i), steps);
        table[i] = Entry { mask, magic: magics[i], shift: 64 - mask.len() as u32, start };
        start += 1 << mask.len();
        i += 1;
    }
    (table, start)
}

static SLIDING: [BitBoard; SLIDING_LEN] = {
    let mut table = [BitBoard::EMPTY; SLIDING_LEN];
    let mut sq = 0;
    while sq < 64 {
        fill(&mut table, sq, &BISHOP_STEPS, &TABLES.bishop[sq]);
        fill(&mut table, sq, &ROOK_STEPS, &TABLES.rook[sq]);
        sq += 1;
    }
    table
};

/// Fills one square's part of the table. The four directions are independent: the
/// attacks are the union of theirs, and so is the product with the magic number
/// the sum. That makes it quick enough for the compiler.
const fn fill(table: &mut [BitBoard; SLIDING_LEN], sq: usize, steps: &[(i32, i32); 4], entry: &Entry) {
    let from = Square::from_index(sq);
    let [a, b, c, d] = [
        direction(from, steps[0], entry),
        direction(from, steps[1], entry),
        direction(from, steps[2], entry),
        direction(from, steps[3], entry),
    ];
    let mut i = 0;
    while i < a.len * b.len {
        let (x, y) = (a.sets[i % a.len], b.sets[i / a.len]);
        let (product, attacks) = (x.0.wrapping_add(y.0), x.1 | y.1);
        let mut j = 0;
        while j < c.len {
            let (product, attacks) = (product.wrapping_add(c.sets[j].0), attacks | c.sets[j].1);
            let mut k = 0;
            while k < d.len {
                let index = product.wrapping_add(d.sets[k].0) >> entry.shift;
                table[entry.start + index as usize] = BitBoard(attacks | d.sets[k].1);
                k += 1;
            }
            j += 1;
        }
        i += 1;
    }
}

/// For every set of blockers in one direction: its product with the magic number,
/// and the squares attacked.
struct Direction {
    sets: [(u64, u64); 64],
    len: usize,
}

const fn direction(from: Square, step: (i32, i32), entry: &Entry) -> Direction {
    let mask = BitBoard(ray(from, step, BitBoard::EMPTY).0 & entry.mask.0);
    let mut sets = [(0, 0); 64];
    let mut len = 0;
    let mut blockers = BitBoard::EMPTY;
    loop {
        sets[len] = (blockers.0.wrapping_mul(entry.magic), ray(from, step, blockers).0);
        len += 1;
        blockers = next_subset(blockers, mask);
        if blockers.is_empty() {
            return Direction { sets, len };
        }
    }
}

/// Steps through every subset of `mask`, starting and ending with the empty one.
const fn next_subset(subset: BitBoard, mask: BitBoard) -> BitBoard {
    BitBoard(subset.0.wrapping_sub(mask.0) & mask.0)
}

/// `between` and `line` for every pair of squares.
static LINES: ([[BitBoard; 64]; 64], [[BitBoard; 64]; 64]) = {
    let mut between = [[BitBoard::EMPTY; 64]; 64];
    let mut line = [[BitBoard::EMPTY; 64]; 64];
    let mut a = 0;
    while a < 64 {
        let from = Square::from_index(a);
        let mut i = 0;
        while i < 8 {
            // Steps 0 and 4, 1 and 5, ... are opposite directions.
            let (step, back) = (KING_STEPS[i], KING_STEPS[(i + 4) % 8]);
            let whole = ray(from, step, BitBoard::EMPTY).0
                | ray(from, back, BitBoard::EMPTY).0
                | BitBoard::from_square(from).0;
            let mut passed = 0;
            let mut sq = from;
            while let Some(next) = offset(sq, step) {
                between[a][next.index()] = BitBoard(passed);
                line[a][next.index()] = BitBoard(whole);
                passed |= BitBoard::from_square(next).0;
                sq = next;
            }
            i += 1;
        }
        a += 1;
    }
    (between, line)
};

// Found by the ignored test `find_magics` below.
#[rustfmt::skip]
const BISHOP_MAGICS: [u64; 64] = [
    0x0410810124140040, 0x4010041884014000, 0x00502a8215408008, 0x0104104200600100,
    0x1122161008200400, 0x000110080c008200, 0x0812021004042090, 0x2082004104882020,
    0x10282022b0010300, 0x0080104400942141, 0x0800490424008000, 0x0802440400802044,
    0x80400110c0050000, 0x0403110108400400, 0x0000044404201800, 0x0122004222012021,
    0x000c142020c48104, 0x0020800408188120, 0x00900002c1020020, 0x0002002020803001,
    0x0302800400a00004, 0x0005000202808400, 0x20010819d8021000, 0xa003000044060100,
    0x0164102041300120, 0x0108280114010800, 0x00041200b000a840, 0x8005080021004100,
    0x010300506100400c, 0x2330010040808d80, 0x818800800920a820, 0x880409442102c200,
    0x0004440420a02000, 0x0008030800b10208, 0x2002405000c80420, 0x0900400a00112200,
    0x0012128400020020, 0x20c40806000a208c, 0x4017480880010400, 0x220c00c0800a0590,
    0x18010108c1006000, 0x4010480210010804, 0x4200402401009012, 0x004000201800a104,
    0x0020880100c28400, 0x0050600800400820, 0x015001020c201088, 0x0004088409004040,
    0x504084046044008c, 0x8084209430080400, 0x0202204508212000, 0x04800ca484110110,
    0x818003a021410180, 0x40c0985081020005, 0x00622822008c0800, 0x0089210102020040,
    0x8001910390104840, 0x0020086404040400, 0x241900020100a200, 0x0114000082840440,
    0x0000092840069200, 0x000a002142120a00, 0x801088a00c044450, 0xd420040d18010015,
];
#[rustfmt::skip]
const ROOK_MAGICS: [u64; 64] = [
    0x0280002080400010, 0x0040022000300040, 0x0200120042800820, 0x0080080004100080,
    0x06000a00100c8860, 0x0d00040053000208, 0x8100008100220004, 0x4100010000e84882,
    0x8121800124400180, 0x0040400040a01000, 0x0090803000a00080, 0x1401000890046100,
    0x2100800800240080, 0x2001000b00040008, 0x0201000200050014, 0x9000800880025100,
    0x60028680024008a0, 0x2610004000e00048, 0x004202002480c410, 0x0801010008a21000,
    0x8028008029840080, 0x1401010002040008, 0x0100040010128108, 0x020202000a408904,
    0x00488001002100c0, 0x0c00500040002008, 0x8400900080200080, 0x0101008900300220,
    0x0004080100050110, 0x0004010040160040, 0x0002002200048801, 0x10a3006200028514,
    0x42404000a0800080, 0x2000426000401000, 0x0000402001003100, 0x2028080080801001,
    0x0401024451000800, 0x1221041008014020, 0x1000320824008110, 0x5010050062000084,
    0x0000400080008028, 0x3102810140010020, 0x1020010242110020, 0x0002d00008008080,
    0x1040080005010010, 0x0212010410020048, 0x0a00900283040048, 0x04080041840a0001,
    0x1001008020520200, 0x02012004401000c0, 0x0309001020024100, 0x0028008210040880,
    0x1125001084080100, 0x8400040006008080, 0x1421001200240100, 0x0000440080490200,
    0x0000800100112441, 0x4001210080104001, 0x0302004014088062, 0x1c10d00021000805,
    0x0306004c21285002, 0x080d000400220801, 0x0018081002438104, 0x3022840300aa4082,
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Sliding attacks found by walking square by square.
    fn walk(from: Square, steps: &[(i32, i32); 4], occupied: BitBoard) -> BitBoard {
        steps.iter().fold(BitBoard::EMPTY, |set, &step| set | ray(from, step, occupied))
    }

    #[test]
    fn magics_match_walking() {
        for sq in (0..64).map(Square::from_index) {
            for (steps, entry, attacks) in [
                (&BISHOP_STEPS, TABLES.bishop[sq.index()], bishop as fn(_, _) -> _),
                (&ROOK_STEPS, TABLES.rook[sq.index()], rook),
            ] {
                let mut blockers = BitBoard::EMPTY;
                loop {
                    // Pieces outside the mask must make no difference.
                    for occupied in [blockers, blockers | !entry.mask] {
                        assert_eq!(attacks(sq, occupied), walk(sq, steps, blockers), "{sq}");
                    }
                    blockers = next_subset(blockers, entry.mask);
                    if blockers.is_empty() {
                        break;
                    }
                }
            }
        }
    }

    #[test]
    fn lines_and_steps() {
        let sq = |text: &str| text.parse::<Square>().unwrap();
        let names = |set: BitBoard| set.map(|sq| sq.to_string()).collect::<Vec<_>>().join(" ");
        assert_eq!(names(between(sq("a1"), sq("d4"))), "b2 c3");
        assert_eq!(names(between(sq("e8"), sq("e5"))), "e6 e7");
        assert!(between(sq("a1"), sq("b3")).is_empty() && line(sq("a1"), sq("b3")).is_empty());
        assert_eq!(line(sq("c1"), sq("e1")), BitBoard::rank(0));
        assert_eq!(names(line(sq("b1"), sq("a2"))), "b1 a2");
        assert_eq!(names(knight(sq("a1"))), "c2 b3");
        assert_eq!(names(king(sq("h8"))), "g7 h7 g8");
        assert_eq!(names(pawn(Color::White, sq("a2"))), "b3");
        assert_eq!(names(pawn(Color::Black, sq("e4"))), "d3 f3");
    }

    /// Searches for magic numbers and prints them:
    /// `cargo test --release find_magics -- --ignored --nocapture`
    #[test]
    #[ignore = "a tool, not a check"]
    fn find_magics() {
        let mut seed = 0x5702_4EF1_5400_0001u64;
        let mut random = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for (name, steps) in [("BISHOP", &BISHOP_STEPS), ("ROOK", &ROOK_STEPS)] {
            println!("#[rustfmt::skip]\nconst {name}_MAGICS: [u64; 64] = [");
            for i in 0..64 {
                let sq = Square::from_index(i);
                let mask = blocker_mask(sq, steps);
                let mut sets = vec![(BitBoard::EMPTY, walk(sq, steps, BitBoard::EMPTY))];
                loop {
                    let next = next_subset(sets.last().unwrap().0, mask);
                    if next.is_empty() {
                        break;
                    }
                    sets.push((next, walk(sq, steps, next)));
                }
                let magic = loop {
                    // Numbers with few bits set work more often.
                    let entry = Entry {
                        mask,
                        magic: random() & random() & random(),
                        shift: 64 - mask.len() as u32,
                        start: 0,
                    };
                    let mut table = vec![None; sets.len()];
                    let works = sets.iter().all(|&(blockers, attacks)| {
                        *table[entry.index(blockers)].get_or_insert(attacks) == attacks
                    });
                    if works {
                        break entry.magic;
                    }
                };
                let (start, end) = (if i % 4 == 0 { "    " } else { " " }, if i % 4 == 3 { ",\n" } else { "," });
                print!("{start}{magic:#018x}{end}");
            }
            println!("];");
        }
    }
}
