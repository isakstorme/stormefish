//! Iterative-deepening principal variation search.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use cozy_chess::util::display_uci_move;
use cozy_chess::{
    BitBoard, Board, Color, Move, Piece, Rank, Square, get_bishop_moves, get_king_moves,
    get_knight_moves, get_pawn_attacks, get_rook_moves,
};

use crate::eval::{PIECE_VALUE, ep_square, evaluate, insufficient_material};

pub const MATE: i32 = 30_000;
const INF: i32 = 31_000;
/// Scores beyond this are "mate in n".
const MATE_BOUND: i32 = MATE - 1_000;
const MAX_PLY: usize = 120;

#[derive(Clone, Debug, Default)]
pub struct Limits {
    pub depth: Option<i32>,
    pub nodes: Option<u64>,
    pub movetime: Option<Duration>,
    /// Remaining clock time and increment for the side to move.
    pub clock: Option<(Duration, Duration)>,
    pub moves_to_go: Option<u32>,
    pub overhead: Duration,
}

impl Limits {
    /// (soft, hard) limits: don't start a new iteration after `soft`, abort at `hard`.
    fn budget(&self) -> (Option<Duration>, Option<Duration>) {
        if let Some(t) = self.movetime {
            let t = t.saturating_sub(self.overhead).max(Duration::from_millis(1));
            return (Some(t), Some(t));
        }
        let Some((time, inc)) = self.clock else {
            return (None, None);
        };
        let moves = self.moves_to_go.unwrap_or(30).clamp(1, 30);
        // Every future move costs overhead too, so set aside whatever the
        // increment will not pay back. Otherwise lag alone loses fast games.
        let reserve = self.overhead + self.overhead.saturating_sub(inc) * moves;
        let time = time.saturating_sub(reserve).max(Duration::from_millis(1));
        let target = time / moves + inc * 3 / 4;
        // Never plan to spend more than a quarter of the clock on one move,
        // unless the time control is about to be reached.
        let cap = if moves <= 3 { time * 3 / 4 / moves } else { time / 4 };
        ((target * 3 / 5).min(cap).into(), (target * 3).min(cap).into())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Bound {
    Exact,
    Lower,
    Upper,
}

#[derive(Clone, Copy)]
struct Entry {
    mv: Option<Move>,
    score: i16,
    depth: i8,
    bound: Bound,
}

impl Entry {
    /// Packs the entry into 42 bits. Never zero, so an empty slot reads as empty.
    fn pack(self) -> u64 {
        let mv = self.mv.map_or(0, |m| {
            let promo = m.promotion.map_or(0, |p| p as u64 + 1);
            1 | (m.from as u64) << 1 | (m.to as u64) << 7 | promo << 13
        });
        let bound = match self.bound {
            Bound::Exact => 1,
            Bound::Lower => 2,
            Bound::Upper => 3,
        };
        mv | (self.score as u16 as u64) << 16 | (self.depth as u8 as u64) << 32 | bound << 40
    }

    fn unpack(data: u64) -> Entry {
        let mv = (data & 1 == 1).then(|| Move {
            from: Square::index((data >> 1 & 63) as usize),
            to: Square::index((data >> 7 & 63) as usize),
            promotion: match data >> 13 & 7 {
                0 => None,
                p => Some(Piece::index(p as usize - 1)),
            },
        });
        let bound = match data >> 40 & 3 {
            1 => Bound::Exact,
            2 => Bound::Lower,
            _ => Bound::Upper,
        };
        Entry { mv, score: (data >> 16) as u16 as i16, depth: (data >> 32) as u8 as i8, bound }
    }
}

/// Transposition table, shared by all search threads without locks. A slot
/// holds the key XORed with the data, so a slot that two threads wrote at the
/// same time fails the key check instead of giving another position's data.
struct Table {
    slots: Vec<[AtomicU64; 2]>,
}

impl Table {
    fn new(mb: usize) -> Table {
        let slots = (0..tt_len(mb)).map(|_| [AtomicU64::new(0), AtomicU64::new(0)]).collect();
        Table { slots }
    }

    fn clear(&self) {
        for slot in &self.slots {
            slot[0].store(0, Ordering::Relaxed);
            slot[1].store(0, Ordering::Relaxed);
        }
    }

    fn slot(&self, key: u64) -> &[AtomicU64; 2] {
        &self.slots[key as usize & (self.slots.len() - 1)]
    }

    fn load(&self, key: u64) -> Option<Entry> {
        let slot = self.slot(key);
        let data = slot[1].load(Ordering::Relaxed);
        (data != 0 && slot[0].load(Ordering::Relaxed) ^ data == key).then(|| Entry::unpack(data))
    }

    fn store(&self, key: u64, entry: Entry) {
        let slot = self.slot(key);
        let data = entry.pack();
        slot[0].store(key ^ data, Ordering::Relaxed);
        slot[1].store(data, Ordering::Relaxed);
    }
}

pub struct Searcher {
    tt: Arc<Table>,
    /// Extra searchers that run alongside this one ("lazy SMP"): they search
    /// the same position and help only by filling the shared table.
    helpers: Vec<Searcher>,
    /// Tells the helpers to stop when this searcher is done.
    helper_stop: Arc<AtomicBool>,
    history: [[[i32; 64]; 64]; 2],
    killers: [[Option<Move>; 2]; MAX_PLY + 1],
    /// Position hashes of the game so far followed by the current search path.
    path: Vec<u64>,
    stop: Arc<AtomicBool>,
    stopped: bool,
    nodes: u64,
    node_limit: u64,
    deadline: Option<Instant>,
    root_best: Option<Move>,
    /// Print UCI `info` lines while searching.
    pub verbose: bool,
}

impl Searcher {
    pub fn new(hash_mb: usize, stop: Arc<AtomicBool>) -> Self {
        Self {
            tt: Arc::new(Table::new(hash_mb)),
            helpers: Vec::new(),
            helper_stop: Arc::default(),
            history: [[[0; 64]; 64]; 2],
            killers: [[None; 2]; MAX_PLY + 1],
            path: Vec::new(),
            stop,
            stopped: false,
            nodes: 0,
            node_limit: u64::MAX,
            deadline: None,
            root_best: None,
            verbose: false,
        }
    }

    pub fn resize(&mut self, hash_mb: usize) {
        self.tt = Arc::new(Table::new(hash_mb));
        for helper in &mut self.helpers {
            helper.tt = self.tt.clone();
        }
    }

    /// Searches with `threads` threads in total.
    pub fn set_threads(&mut self, threads: usize) {
        self.helpers = (1..threads.max(1))
            .map(|_| {
                let mut helper = Searcher::new(1, self.helper_stop.clone());
                helper.tt = self.tt.clone();
                helper
            })
            .collect();
    }

    pub fn new_game(&mut self) {
        self.tt.clear();
        self.history = [[[0; 64]; 64]; 2];
        for helper in &mut self.helpers {
            helper.history = [[[0; 64]; 64]; 2];
        }
    }

    /// Finds the best move. `game` holds `hash_without_ep` of every earlier
    /// position in the game. Returns `None` only if there are no legal moves.
    pub fn search(&mut self, board: &Board, game: &[u64], limits: &Limits) -> Option<(Move, i32)> {
        if self.helpers.is_empty() {
            return self.search_alone(board, game, limits);
        }
        let mut helpers = std::mem::take(&mut self.helpers);
        self.helper_stop.store(false, Ordering::Relaxed);
        let result = std::thread::scope(|scope| {
            for helper in &mut helpers {
                std::thread::Builder::new()
                    .stack_size(32 << 20)
                    .spawn_scoped(scope, || helper.search_alone(board, game, &Limits::default()))
                    .expect("failed to start a search thread");
            }
            let result = self.search_alone(board, game, limits);
            self.helper_stop.store(true, Ordering::Relaxed);
            result
        });
        self.helpers = helpers;
        result
    }

    fn search_alone(&mut self, board: &Board, game: &[u64], limits: &Limits) -> Option<(Move, i32)> {
        let start = Instant::now();
        let (soft, hard) = limits.budget();
        self.deadline = hard.map(|t| start + t);
        self.node_limit = limits.nodes.unwrap_or(u64::MAX);
        self.nodes = 0;
        self.stopped = false;
        self.path = game.to_vec();
        self.killers = [[None; 2]; MAX_PLY + 1];
        for h in self.history.iter_mut().flatten().flatten() {
            *h /= 4;
        }

        let legal = all_moves(board);
        let mut best = *legal.first()?;
        let mut score = 0;
        let max_depth = limits.depth.unwrap_or(100).clamp(1, 100);

        for depth in 1..=max_depth {
            self.root_best = None;
            let mut window = 25;
            let (mut alpha, mut beta) =
                if depth >= 5 { (score - window, score + window) } else { (-INF, INF) };
            let value = loop {
                let v = self.pvs(board, depth, alpha.max(-INF), beta.min(INF), 0, false);
                if self.stopped {
                    break v;
                }
                window *= 3;
                if v <= alpha && alpha > -INF {
                    alpha = if window > 1000 { -INF } else { v - window };
                } else if v >= beta && beta < INF {
                    beta = if window > 1000 { INF } else { v + window };
                } else {
                    break v;
                }
            };
            // An interrupted iteration still counts if it settled on a move:
            // the previous best move is always searched first.
            if let Some(mv) = self.root_best {
                best = mv;
            }
            if self.stopped {
                break;
            }
            score = value;
            if self.verbose {
                self.report(board, depth, score, start.elapsed());
            }
            let timed = limits.clock.is_some();
            if soft.is_some_and(|t| start.elapsed() >= t)
                || (timed && (legal.len() == 1 || MATE - score.abs() <= depth))
            {
                break;
            }
        }
        Some((best, score))
    }

    fn report(&self, board: &Board, depth: i32, score: i32, elapsed: Duration) {
        let score = if score.abs() > MATE_BOUND {
            let plies = MATE - score.abs();
            format!("mate {}", (plies + 1) / 2 * score.signum())
        } else {
            format!("cp {score}")
        };
        let nps = (self.nodes as f64 / elapsed.as_secs_f64().max(1e-6)) as u64;
        let mut pv = String::new();
        let mut b = board.clone();
        let mut next = self.root_best;
        for _ in 0..depth {
            let Some(mv) = next.filter(|&m| b.is_legal(m)) else { break };
            pv += &format!(" {}", display_uci_move(&b, mv));
            b.play_unchecked(mv);
            next = self.tt.load(b.hash()).and_then(|e| e.mv);
        }
        println!(
            "info depth {depth} score {score} nodes {} nps {nps} time {} pv{pv}",
            self.nodes,
            elapsed.as_millis()
        );
    }

    fn out_of_time(&mut self) -> bool {
        if !self.stopped && (self.nodes & 1023 == 0 || self.nodes >= self.node_limit) {
            self.stopped = self.nodes >= self.node_limit
                || self.stop.load(Ordering::Relaxed)
                || self.deadline.is_some_and(|d| Instant::now() >= d);
        }
        self.stopped
    }

    fn is_repetition(&self, board: &Board) -> bool {
        let key = board.hash_without_ep();
        // `path` ends with the parent position, so same-side positions start two from the end.
        self.path
            .iter()
            .rev()
            .take(board.halfmove_clock() as usize)
            .skip(1)
            .step_by(2)
            .any(|&k| k == key)
    }

    fn pvs(
        &mut self,
        board: &Board,
        mut depth: i32,
        mut alpha: i32,
        mut beta: i32,
        ply: usize,
        null_ok: bool,
    ) -> i32 {
        let in_check = !board.checkers().is_empty();
        if in_check {
            depth += 1;
        }
        if depth <= 0 {
            return self.quiesce(board, alpha, beta, ply);
        }
        self.nodes += 1;
        if self.out_of_time() {
            return 0;
        }
        if ply > 0 {
            if self.is_repetition(board) || insufficient_material(board) {
                return 0;
            }
            if board.halfmove_clock() >= 100 {
                // Checkmate takes precedence over the fifty-move rule.
                let mated = in_check && all_moves(board).is_empty();
                return if mated { ply as i32 - MATE } else { 0 };
            }
            if ply >= MAX_PLY {
                return evaluate(board);
            }
            alpha = alpha.max(ply as i32 - MATE);
            beta = beta.min(MATE - ply as i32 - 1);
            if alpha >= beta {
                return alpha;
            }
        }

        let pv_node = beta - alpha > 1;
        let key = board.hash();
        let mut tt_move = None;
        if let Some(entry) = self.tt.load(key) {
            tt_move = entry.mv;
            let s = from_tt(entry.score as i32, ply);
            if !pv_node
                && ply > 0
                && entry.depth as i32 >= depth
                && match entry.bound {
                    Bound::Exact => true,
                    Bound::Lower => s >= beta,
                    Bound::Upper => s <= alpha,
                }
            {
                return s;
            }
        }
        // Without a hash move to try first, a shallower search is cheaper overall.
        if tt_move.is_none() && depth >= 5 && ply > 0 {
            depth -= 1;
        }

        let us = board.side_to_move();
        let eval = evaluate(board);
        if !pv_node && !in_check && beta.abs() < MATE_BOUND {
            // Reverse futility: far enough ahead that a quiet move will hold beta.
            if depth <= 6 && eval - 80 * depth >= beta {
                return eval;
            }
            // Null move: if passing still beats beta, a real move will too.
            // Skipped in pawn endings, where zugzwang is common.
            let heavy = board.colors(us)
                & !(board.pieces(Piece::Pawn) | board.pieces(Piece::King));
            if null_ok && depth >= 3 && eval >= beta && !heavy.is_empty() {
                if let Some(next) = board.null_move() {
                    let r = 3 + depth / 4;
                    self.path.push(board.hash_without_ep());
                    let s = -self.pvs(&next, depth - 1 - r, -beta, -beta + 1, ply + 1, false);
                    self.path.pop();
                    if self.stopped {
                        return 0;
                    }
                    if s >= beta {
                        return if s > MATE_BOUND { beta } else { s };
                    }
                }
            }
        }

        let moves = all_moves(board);
        if moves.is_empty() {
            return if in_check { ply as i32 - MATE } else { 0 };
        }
        let mut scored = self.score_moves(board, &moves, tt_move, ply);

        let old_alpha = alpha;
        let mut best = -INF;
        let mut best_move = None;
        let mut quiets: Vec<Move> = Vec::new();
        self.path.push(board.hash_without_ep());
        for i in 0..scored.len() {
            let mv = pick(&mut scored, i);
            let quiet = !is_capture(board, mv) && mv.promotion.is_none();
            let mut next = board.clone();
            next.play_unchecked(mv);
            let gives_check = !next.checkers().is_empty();

            if quiet && !pv_node && !in_check && !gives_check && best > -MATE_BOUND {
                // Late quiet moves at low depth, or quiet moves in a hopeless
                // position, very rarely change the result.
                if depth <= 4 && quiets.len() as i32 > 4 + depth * depth * 2 {
                    continue;
                }
                if depth <= 5 && eval + 100 + 100 * depth <= alpha {
                    continue;
                }
            }

            let mut s;
            if i == 0 {
                s = -self.pvs(&next, depth - 1, -beta, -alpha, ply + 1, true);
            } else {
                // Late move reductions.
                let mut r = 0;
                if quiet && depth >= 3 && i >= 3 && !in_check {
                    r = (0.5 + (depth as f32).ln() * (i as f32).ln() / 2.0) as i32;
                    r -= pv_node as i32 + gives_check as i32;
                    r = r.clamp(0, depth - 2);
                }
                s = -self.pvs(&next, depth - 1 - r, -alpha - 1, -alpha, ply + 1, true);
                if s > alpha && r > 0 {
                    s = -self.pvs(&next, depth - 1, -alpha - 1, -alpha, ply + 1, true);
                }
                if s > alpha && s < beta {
                    s = -self.pvs(&next, depth - 1, -beta, -alpha, ply + 1, true);
                }
            }
            if self.stopped {
                break;
            }
            if s > best {
                best = s;
                if s > alpha {
                    alpha = s;
                    best_move = Some(mv);
                    if ply == 0 {
                        self.root_best = Some(mv);
                    }
                    if alpha >= beta {
                        if quiet {
                            self.reward(us, mv, &quiets, depth, ply);
                        }
                        break;
                    }
                }
            }
            if quiet {
                quiets.push(mv);
            }
        }
        self.path.pop();
        if self.stopped {
            return 0;
        }

        self.tt.store(key, Entry {
            mv: best_move.or(tt_move),
            score: to_tt(best, ply) as i16,
            depth: depth.min(127) as i8,
            bound: if best >= beta {
                Bound::Lower
            } else if best > old_alpha {
                Bound::Exact
            } else {
                Bound::Upper
            },
        });
        best
    }

    /// Resolves captures so the static evaluation is never taken mid-exchange.
    fn quiesce(&mut self, board: &Board, mut alpha: i32, beta: i32, ply: usize) -> i32 {
        self.nodes += 1;
        if self.out_of_time() {
            return 0;
        }
        if insufficient_material(board) {
            return 0;
        }
        let in_check = !board.checkers().is_empty();
        if ply >= MAX_PLY {
            return evaluate(board);
        }
        let mut best = -INF;
        let moves = if in_check {
            let moves = all_moves(board);
            if moves.is_empty() {
                return ply as i32 - MATE;
            }
            moves
        } else {
            best = evaluate(board);
            if best >= beta {
                return best;
            }
            alpha = alpha.max(best);
            noisy_moves(board)
        };
        let stand_pat = best;
        let mut scored = self.score_moves(board, &moves, None, ply);
        for i in 0..scored.len() {
            let mv = pick(&mut scored, i);
            if !in_check {
                // Even winning the piece outright would not reach alpha.
                if mv.promotion.is_none() && stand_pat + victim_value(board, mv) + 200 <= alpha {
                    continue;
                }
                if see(board, mv) < 0 {
                    continue;
                }
            }
            let mut next = board.clone();
            next.play_unchecked(mv);
            let s = -self.quiesce(&next, -beta, -alpha, ply + 1);
            if self.stopped {
                return 0;
            }
            if s > best {
                best = s;
                alpha = alpha.max(s);
                if alpha >= beta {
                    break;
                }
            }
        }
        best
    }

    fn reward(&mut self, us: Color, mv: Move, tried: &[Move], depth: i32, ply: usize) {
        if self.killers[ply][0] != Some(mv) {
            self.killers[ply][1] = self.killers[ply][0];
            self.killers[ply][0] = Some(mv);
        }
        let bonus = (depth * depth * 16).min(1200);
        let table = &mut self.history[us as usize];
        let mut update = |m: Move, delta: i32| {
            let h = &mut table[m.from as usize][m.to as usize];
            *h += delta - *h * delta.abs() / 16_384;
        };
        update(mv, bonus);
        for &m in tried {
            update(m, -bonus);
        }
    }

    fn score_moves(
        &self,
        board: &Board,
        moves: &[Move],
        tt_move: Option<Move>,
        ply: usize,
    ) -> Vec<(i32, Move)> {
        let us = board.side_to_move() as usize;
        moves
            .iter()
            .map(|&mv| {
                let score = if Some(mv) == tt_move {
                    1_000_000
                } else if is_capture(board, mv) || mv.promotion == Some(Piece::Queen) {
                    let attacker = board.piece_on(mv.from).unwrap();
                    let gain = victim_value(board, mv) * 16 - attacker as i32
                        + mv.promotion.map_or(0, |p| PIECE_VALUE[p as usize]);
                    if see(board, mv) >= 0 { 100_000 + gain } else { -100_000 + gain }
                } else if self.killers[ply][0] == Some(mv) {
                    90_000
                } else if self.killers[ply][1] == Some(mv) {
                    80_000
                } else {
                    self.history[us][mv.from as usize][mv.to as usize]
                };
                (score, mv)
            })
            .collect()
    }
}

fn tt_len(mb: usize) -> usize {
    let n = (mb.max(1) << 20) / size_of::<[AtomicU64; 2]>();
    // Round down to a power of two so a mask can index the table.
    1 << n.ilog2()
}

fn to_tt(score: i32, ply: usize) -> i32 {
    match score {
        s if s > MATE_BOUND => s + ply as i32,
        s if s < -MATE_BOUND => s - ply as i32,
        s => s,
    }
}

fn from_tt(score: i32, ply: usize) -> i32 {
    match score {
        s if s > MATE_BOUND => s - ply as i32,
        s if s < -MATE_BOUND => s + ply as i32,
        s => s,
    }
}

/// Selection sort step: swaps the best remaining move into position `i`.
fn pick(moves: &mut [(i32, Move)], i: usize) -> Move {
    let mut best = i;
    for j in i + 1..moves.len() {
        if moves[j].0 > moves[best].0 {
            best = j;
        }
    }
    moves.swap(i, best);
    moves[i].1
}

pub fn all_moves(board: &Board) -> Vec<Move> {
    let mut moves = Vec::with_capacity(48);
    board.generate_moves(|set| {
        moves.extend(set);
        false
    });
    moves
}

/// Captures and queen promotions.
fn noisy_moves(board: &Board) -> Vec<Move> {
    let us = board.side_to_move();
    let enemies = board.colors(!us);
    let mut pawn_targets = enemies | Rank::Eighth.relative_to(us).bitboard();
    if let Some(sq) = ep_square(board) {
        pawn_targets |= sq.bitboard();
    }
    let mut moves = Vec::with_capacity(16);
    board.generate_moves(|mut set| {
        set.to &= if set.piece == Piece::Pawn { pawn_targets } else { enemies };
        moves.extend(set.into_iter().filter(|m| matches!(m.promotion, None | Some(Piece::Queen))));
        false
    });
    moves
}

fn is_en_passant(board: &Board, mv: Move) -> bool {
    ep_square(board) == Some(mv.to) && board.piece_on(mv.from) == Some(Piece::Pawn)
}

/// Castling is encoded as the king taking its own rook, so checking that the
/// target is occupied is not enough.
fn is_capture(board: &Board, mv: Move) -> bool {
    board.colors(!board.side_to_move()).has(mv.to) || is_en_passant(board, mv)
}

fn victim_value(board: &Board, mv: Move) -> i32 {
    if !is_capture(board, mv) {
        return 0;
    }
    PIECE_VALUE[board.piece_on(mv.to).unwrap_or(Piece::Pawn) as usize]
}

fn attackers(board: &Board, sq: Square, occ: BitBoard) -> BitBoard {
    let queens = board.pieces(Piece::Queen);
    (get_pawn_attacks(sq, Color::White) & board.colored_pieces(Color::Black, Piece::Pawn))
        | (get_pawn_attacks(sq, Color::Black) & board.colored_pieces(Color::White, Piece::Pawn))
        | (get_knight_moves(sq) & board.pieces(Piece::Knight))
        | (get_king_moves(sq) & board.pieces(Piece::King))
        | (get_bishop_moves(sq, occ) & (board.pieces(Piece::Bishop) | queens))
        | (get_rook_moves(sq, occ) & (board.pieces(Piece::Rook) | queens))
}

/// Static exchange evaluation: material won by `mv` if both sides keep
/// recapturing on the target square with their least valuable piece.
fn see(board: &Board, mv: Move) -> i32 {
    let mut gain = [0i32; 34];
    let mut depth = 0;
    let mut side = board.side_to_move();
    let mut from = mv.from;
    let mut piece = board.piece_on(from).unwrap();
    let mut occ = board.occupied();
    if is_en_passant(board, mv) {
        occ ^= Square::new(mv.to.file(), mv.from.rank()).bitboard();
    }
    gain[0] = victim_value(board, mv);
    loop {
        depth += 1;
        gain[depth] = PIECE_VALUE[piece as usize] - gain[depth - 1];
        if gain[depth].max(-gain[depth - 1]) < 0 {
            break;
        }
        occ ^= from.bitboard();
        side = !side;
        let available = attackers(board, mv.to, occ) & occ & board.colors(side);
        let Some(next) = Piece::ALL
            .into_iter()
            .find_map(|p| (available & board.pieces(p)).next_square().map(|sq| (p, sq)))
        else {
            break;
        };
        (piece, from) = next;
    }
    while depth > 1 {
        depth -= 1;
        gain[depth - 1] = -gain[depth].max(-gain[depth - 1]);
    }
    gain[0]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(fen: &str, depth: i32) -> (String, i32) {
        let mut s = Searcher::new(16, Arc::default());
        let limits = Limits { depth: Some(depth), ..Default::default() };
        let (mv, score) = s.search(&fen.parse().unwrap(), &[], &limits).unwrap();
        (mv.to_string(), score)
    }

    #[test]
    fn finds_mates() {
        let (mv, score) = run("6k1/5ppp/8/8/8/8/8/R3K3 w - - 0 1", 4);
        assert_eq!((mv.as_str(), score), ("a1a8", MATE - 1));
        // Queen and king versus king, mate in two.
        let (_, score) = run("7k/8/5K2/8/8/8/8/6Q1 w - - 0 1", 6);
        assert!(score >= MATE - 3, "{score}");
    }

    #[test]
    fn table_entries_survive_packing() {
        for mv in ["e2e4", "a7a8q", "h2h1n", "e1g1"] {
            for (score, depth, bound) in [(0, 0, Bound::Exact), (-29_990, 127, Bound::Lower), (31_000, -1, Bound::Upper)] {
                let e = Entry { mv: Some(mv.parse().unwrap()), score, depth, bound };
                let u = Entry::unpack(e.pack());
                assert_eq!((u.mv, u.score, u.depth), (e.mv, score, depth));
                assert!(u.bound == bound);
            }
        }
        let table = Table::new(1);
        assert!(table.load(12345).is_none());
        table.store(12345, Entry { mv: None, score: 7, depth: 3, bound: Bound::Exact });
        assert_eq!(table.load(12345).unwrap().score, 7);
        assert!(table.load(12345 + (1 << 40)).is_none());
    }

    #[test]
    fn searches_with_several_threads() {
        let mut s = Searcher::new(16, Arc::default());
        s.set_threads(4);
        let limits = Limits { depth: Some(6), ..Default::default() };
        let board = "6k1/5ppp/8/8/8/8/8/R3K3 w - - 0 1".parse().unwrap();
        let (mv, score) = s.search(&board, &[], &limits).unwrap();
        assert_eq!((mv.to_string().as_str(), score), ("a1a8", MATE - 1));
    }

    #[test]
    fn no_moves_returns_none() {
        let board = "7k/5Q2/6K1/8/8/8/8/8 b - - 0 1".parse().unwrap();
        let mut s = Searcher::new(1, Arc::default());
        assert!(s.search(&board, &[], &Limits::default()).is_none());
    }

    #[test]
    fn exchange_evaluation() {
        let check = |fen: &str, mv: &str, want: i32| {
            assert_eq!(see(&fen.parse().unwrap(), mv.parse().unwrap()), want, "{fen} {mv}");
        };
        check("1k1r4/1pp4p/p7/4p3/8/P5P1/1PP4P/2K1R3 w - - 0 1", "e1e5", 100);
        // Pawn protected by a pawn: rook for pawn.
        check("4k3/8/3p4/4p3/8/8/8/4R1K1 w - - 0 1", "e1e5", 100 - 500);
        // Plain en passant.
        check("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1", "e5d6", 100);
    }

    #[test]
    fn detects_repetition() {
        let mut s = Searcher::new(1, Arc::default());
        let mut board = Board::default();
        for mv in ["g1f3", "g8f6", "f3g1", "f6g8"] {
            assert!(!s.is_repetition(&board));
            s.path.push(board.hash_without_ep());
            board.play(mv.parse().unwrap());
        }
        assert!(s.is_repetition(&board));
        // A pawn move makes every earlier position unreachable.
        s.path.push(board.hash_without_ep());
        board.play("e2e4".parse().unwrap());
        assert!(!s.is_repetition(&board));
    }

    #[test]
    fn reserves_time_for_lag_without_increment() {
        let hard = |ms: u64, inc: u64| {
            let limits = Limits {
                clock: Some((Duration::from_millis(ms), Duration::from_millis(inc))),
                overhead: Duration::from_millis(200),
                ..Default::default()
            };
            limits.budget().1.unwrap()
        };
        assert!(hard(5_000, 0) <= Duration::from_millis(1));
        assert!(hard(5_000, 1_000) >= Duration::from_millis(500));
    }

    #[test]
    fn clock_budget_never_exceeds_remaining_time() {
        for ms in [1u64, 50, 500, 10_000, 600_000] {
            for inc in [0u64, 1000, 30_000] {
                let limits = Limits {
                    clock: Some((Duration::from_millis(ms), Duration::from_millis(inc))),
                    overhead: Duration::from_millis(50),
                    ..Default::default()
                };
                let (soft, hard) = limits.budget();
                assert!(soft <= hard);
                assert!(hard.unwrap() <= Duration::from_millis(ms));
            }
        }
    }
}
