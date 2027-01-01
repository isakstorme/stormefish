//! Iterative-deepening principal variation search.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use crate::bitboard::BitBoard;
use crate::eval::{PIECE_VALUE, insufficient_material};
use crate::network::{Evaluator, MAX_SCORE};
use crate::params;
use crate::position::Position;
use crate::time::{Limits, patience, ponder_deadline};
use crate::tt::{Bound, Entry, Table};
use crate::types::{Color, Move, Piece, Square};

pub const MATE: i32 = 30_000;
const INF: i32 = 31_000;
/// Scores beyond this are "mate in n".
const MATE_BOUND: i32 = MATE - 1_000;
const MAX_PLY: usize = 120;
/// Quiet moves are ordered by the sum of three history scores, which must stay
/// below the killer moves (80,000).
const HISTORY_MAX: i32 = 16_384;
/// The static evaluation is corrected by at most this many centipawns.
const CORRECTION_MAX: i32 = 64;
const _: () = assert!(
    MAX_SCORE as i32 + CORRECTION_MAX < MATE_BOUND,
    "a corrected evaluation must not look like a mate score",
);

/// Move ordering: the hash move first, then captures that do not lose material, killer
/// moves, other quiet moves, and captures that do lose material. This is added to the
/// score of a good capture, and subtracted for a losing one.
const HASH_MOVE: i32 = 1_000_000;
const CAPTURE: i32 = 100_000;
/// How far a shallower search must beat beta to stop there, in centipawns.
const PROBCUT_MARGIN: i32 = 180;

/// The move played at a ply: the piece that moved and its destination.
type Played = Option<(Piece, Square)>;

/// Scores for moves by [piece][destination].
type MoveScores = [[i16; 64]; 6];

/// Continuation history: how well quiet moves did right after a certain earlier
/// move. The idea is described on
/// <https://www.chessprogramming.org/History_Heuristic>.
struct Continuation(Vec<MoveScores>);

impl Continuation {
    fn new() -> Self {
        // A `Vec`, so the table (0.6 MB) is never built on the stack.
        Self(vec![[[0; 64]; 6]; 2 * 6 * 64])
    }

    /// `us` is the side to move now, not the side that played `earlier`.
    fn index(us: Color, (piece, to): (Piece, Square)) -> usize {
        (us as usize * 6 + piece as usize) * 64 + to.index()
    }

    /// The scores of the moves of `us` after `earlier`, if there was such a move.
    fn after(&self, us: Color, earlier: Played) -> Option<&MoveScores> {
        earlier.map(|m| &self.0[Self::index(us, m)])
    }

    fn update(&mut self, us: Color, earlier: Played, (piece, to): (Piece, Square), delta: i32) {
        if let Some(m) = earlier {
            let h = &mut self.0[Self::index(us, m)][piece as usize][to.index()];
            *h = adjusted(*h as i32, delta) as i16;
        }
    }

    fn values(&mut self) -> impl Iterator<Item = &mut i16> {
        self.0.iter_mut().flatten().flatten()
    }
}

/// Correction history: how far the result of the search was from the static evaluation,
/// on average. The network makes similar mistakes in positions with the same pawns, and in
/// positions where White or Black has the same other pieces. So there are three tables,
/// each by [side to move][hash]. The idea is described on
/// <https://www.chessprogramming.org/Static_Evaluation_Correction_History>; the numbers
/// are our own.
struct Corrections(Vec<[[i16; Corrections::SIZE]; 2]>);

impl Corrections {
    /// Entries for each side, a power of two. Two structures can share an entry, which is
    /// rare and does little harm.
    const SIZE: usize = 16_384;
    /// One centipawn is this number in the tables, so that small differences count.
    const UNIT: i32 = 256;
    /// The weight of a new result is a part of this.
    const FULL_WEIGHT: i32 = 64;
    /// Limit of each average, in centipawns. Higher than that of the correction, so that
    /// one table can say more when the others know little.
    const AVERAGE_MAX: i32 = 100;
    const TABLES: usize = 3;

    fn new() -> Self {
        Self(vec![[[0; Self::SIZE]; 2]; Self::TABLES])
    }

    /// The side to move, and the place in each table.
    fn index(board: &Position) -> (usize, [usize; Self::TABLES]) {
        let hashes =
            [board.pawn_hash(), board.piece_hash(Color::White), board.piece_hash(Color::Black)];
        (board.side_to_move() as usize, hashes.map(|hash| hash as usize % Self::SIZE))
    }

    /// What to add to the static evaluation, in centipawns: the mean of the tables.
    fn get(&self, board: &Position) -> i32 {
        let (side, places) = Self::index(board);
        let sum: i32 = self.0.iter().zip(places).map(|(table, i)| table[side][i] as i32).sum();
        (sum / (Self::TABLES as i32 * Self::UNIT)).clamp(-CORRECTION_MAX, CORRECTION_MAX)
    }

    /// Moves the averages towards `difference`, the result of a search minus the evaluation
    /// without correction. A deeper search counts more. The difference is limited, so one
    /// large surprise cannot decide an average, and the averages have the same limit.
    fn learn(&mut self, board: &Position, difference: i32, depth: i32) {
        let (side, places) = Self::index(board);
        let new = difference.clamp(-Self::AVERAGE_MAX, Self::AVERAGE_MAX) * Self::UNIT;
        let weight = (depth + 1).clamp(1, 16);
        for (table, i) in self.0.iter_mut().zip(places) {
            let average = &mut table[side][i];
            *average += ((new - *average as i32) * weight / Self::FULL_WEIGHT) as i16;
        }
    }

    fn clear(&mut self) {
        self.0.iter_mut().flatten().for_each(|side| side.fill(0));
    }
}

/// Whether the result of a search tells that the evaluation was wrong, and in which
/// direction. A lower bound below the evaluation does not: the real score may be equal to
/// it. The same goes for an upper bound above it. Mate scores are not on the same scale.
fn corrects(score: i32, bound: Bound, eval: i32) -> bool {
    score.abs() < MATE_BOUND
        && match bound {
            Bound::Exact => true,
            Bound::Lower => score > eval,
            Bound::Upper => score < eval,
        }
}

/// A history score after a bonus or penalty. The pull towards zero keeps it
/// within +-`HISTORY_MAX`.
fn adjusted(h: i32, delta: i32) -> i32 {
    h + delta - h * delta.abs() / HISTORY_MAX
}

pub struct Searcher {
    tt: Arc<Table>,
    /// Extra searchers that run alongside this one ("lazy SMP"): they search
    /// the same position and help only by filling the shared table.
    helpers: Vec<Searcher>,
    /// Tells the helpers to stop when this searcher is done.
    helper_stop: Arc<AtomicBool>,
    history: [[[i32; 64]; 64]; 2],
    /// Scores after the opponent's last move, and after our own move before it.
    continuation: [Continuation; 2],
    corrections: Corrections,
    /// The move played at each ply of the current search path; `None` for a
    /// null move.
    played: [Played; MAX_PLY + 1],
    killers: [[Option<Move>; 2]; MAX_PLY + 1],
    /// Corrected static evaluation at each ply of the current line, for the side to
    /// move there. `None` where it was in check.
    evals: [Option<i32>; MAX_PLY + 1],
    /// A move the next call of `pvs` must leave out; see `is_singular`.
    left_out: Option<Move>,
    /// Depth of the current iteration.
    root_depth: i32,
    /// Position hashes of the game so far followed by the current search path.
    path: Vec<u64>,
    /// The scored moves of every node on the current search path, one node after
    /// another. Sharing one list saves an allocation for each node.
    moves: Vec<(i32, Move)>,
    /// The quiet moves searched so far, for the same nodes.
    quiets: Vec<Move>,
    evaluator: Evaluator,
    stop: Arc<AtomicBool>,
    stopped: bool,
    nodes: u64,
    node_limit: u64,
    start: Instant,
    /// The hard limit on the time, and the moment when it is reached. While pondering, that
    /// moment is not known yet.
    hard: Option<Duration>,
    deadline: Option<Instant>,
    /// While pondering: `Limits::ponderhit`.
    pondering: Option<Arc<OnceLock<Instant>>>,
    /// Pondering has already taken as long as the move is worth.
    ready: bool,
    root_best: Option<Move>,
    /// Nodes this search spent on each move in the root position.
    root_nodes: Vec<(Move, u64)>,
    /// The last depth that was searched to the end, with its best move and score.
    finished: Option<(i32, Move, i32)>,
    /// The opponent's most likely reply to the best move.
    reply: Option<Move>,
    /// Moves that may not be played in the root position, to find the best of the others.
    pub excluded: Vec<Move>,
    /// How many of the best moves to show with a score of their own (MultiPV). One for
    /// playing: more take time from finding the best move.
    pub lines: usize,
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
            continuation: [Continuation::new(), Continuation::new()],
            corrections: Corrections::new(),
            played: [None; MAX_PLY + 1],
            killers: [[None; 2]; MAX_PLY + 1],
            evals: [None; MAX_PLY + 1],
            left_out: None,
            root_depth: 0,
            path: Vec::new(),
            moves: Vec::new(),
            quiets: Vec::new(),
            evaluator: Evaluator::new(MAX_PLY),
            stop,
            stopped: false,
            nodes: 0,
            node_limit: u64::MAX,
            start: Instant::now(),
            hard: None,
            deadline: None,
            pondering: None,
            ready: false,
            root_best: None,
            root_nodes: Vec::new(),
            finished: None,
            reply: None,
            excluded: Vec::new(),
            lines: 1,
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
        self.clear_history();
        for helper in &mut self.helpers {
            helper.clear_history();
        }
    }

    fn clear_history(&mut self) {
        self.history = [[[0; 64]; 64]; 2];
        for h in self.continuation.iter_mut().flat_map(Continuation::values) {
            *h = 0;
        }
        self.corrections.clear();
    }

    /// Nodes visited by the last search, not counting helper threads.
    pub fn nodes(&self) -> u64 {
        self.nodes
    }

    /// The last depth that the search finished, with the best move and its score there.
    /// `search` can return a better move from a deeper search that was cut short, but then
    /// with the score of this one.
    pub fn finished(&self) -> Option<(i32, Move, i32)> {
        self.finished
    }

    /// The reply that the last search expects to its best move, if it knows one.
    pub fn reply(&self) -> Option<Move> {
        self.reply
    }

    /// The best reply to a move according to the table.
    pub fn table_reply(&self, board: &Position, mv: Move) -> Option<Move> {
        let mut next = board.clone();
        next.play(mv);
        // Two positions can have the same key, so the move may be impossible here.
        self.tt.load(next.hash())?.mv.filter(|&reply| next.is_legal(reply))
    }

    /// Finds the best move. `game` holds the hash of every earlier
    /// position in the game. Returns `None` only if there are no moves to
    /// choose from.
    pub fn search(&mut self, board: &Position, game: &[u64], limits: &Limits) -> Option<(Move, i32)> {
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

    fn search_alone(&mut self, board: &Position, game: &[u64], limits: &Limits) -> Option<(Move, i32)> {
        self.start = Instant::now();
        let start = self.start;
        let (soft, hard) = limits.budget();
        self.hard = hard;
        self.pondering = limits.ponderhit.clone();
        self.deadline = hard.filter(|_| self.pondering.is_none()).map(|t| start + t);
        self.ready = false;
        self.node_limit = limits.nodes.unwrap_or(u64::MAX);
        self.nodes = 0;
        self.finished = None;
        self.reply = None;
        self.stopped = false;
        self.path = game.to_vec();
        self.moves.clear();
        self.quiets.clear();
        self.killers = [[None; 2]; MAX_PLY + 1];
        for h in self.history.iter_mut().flatten().flatten() {
            *h /= 4;
        }
        for table in &mut self.continuation {
            table.values().for_each(|h| *h /= 4);
        }
        self.played = [None; MAX_PLY + 1];

        let mut legal = board.legal_moves();
        legal.retain(|mv| !self.excluded.contains(mv));
        let mut best = *legal.first()?;
        self.root_nodes = legal.iter().map(|&mv| (mv, 0)).collect();
        let mut score = 0;
        // Iterations in a row that kept the best move.
        let mut stable = 0;
        let max_depth = limits.depth.unwrap_or(100).clamp(1, 100);
        // The scores of the lines after the first, at the depth before.
        let mut other_scores = vec![0; self.lines.clamp(1, legal.len()) - 1];

        for depth in 1..=max_depth {
            self.root_best = None;
            self.root_depth = depth;
            let mut value = self.search_root(board, depth, score);
            // An interrupted iteration still counts if it settled on a move:
            // the previous best move is always searched first.
            if let Some(mv) = self.root_best {
                stable = if mv == best { stable + 1 } else { 0 };
                // In a long search, the table may have lost the reply that it knew before.
                let known = self.reply.filter(|_| mv == best);
                best = mv;
                self.reply = self.table_reply(board, best).or(known);
            }
            if self.stopped {
                break;
            }
            let others = self.other_lines(board, depth, best, &mut other_scores);
            // Without the best move, a search can find a better one that the first missed.
            // If it was stopped, only the finished lines count, and the best move stays.
            let mut lines = vec![(best, value)];
            lines.extend(others);
            if !self.stopped {
                lines.sort_by_key(|&(_, score)| -score);
                if lines[0].0 != best {
                    (best, value) = lines[0];
                    stable = 0;
                    self.reply = self.table_reply(board, best);
                    // So that the next depth searches this move first, and still has it if
                    // it is stopped early.
                    self.tt.store(self.root_key(board), Entry {
                        mv: Some(best),
                        score: to_tt(value, 0) as i16,
                        depth: depth.min(127) as i8,
                        bound: Bound::Exact,
                    });
                }
            }
            score = value;
            self.finished = Some((depth, best, score));
            if self.verbose {
                for (i, &(mv, score)) in lines.iter().enumerate() {
                    let number = (self.lines > 1).then_some(i + 1);
                    self.report(board, depth, number, mv, score, start.elapsed());
                }
            }
            if self.stopped {
                break;
            }
            let timed = limits.clock.is_some();
            // A fixed time for the move takes precedence over a clock, and is used in full.
            let soft = if timed && limits.movetime.is_none() {
                soft.map(|t| t.mul_f64(patience(stable, self.effort(best))))
            } else {
                soft
            };
            let mate = timed && MATE - score.abs() <= depth;
            let enough =
                soft.is_some_and(|t| start.elapsed() >= t) || (timed && legal.len() == 1) || mate;
            // While pondering, more time costs nothing, and even with one legal move it
            // fills the table for the next one. Only a mate leaves nothing to find.
            self.ready = enough;
            if enough && (mate || !self.is_pondering()) {
                break;
            }
        }
        Some((best, score))
    }

    /// The root position's key in the table. Without some of its moves, it is another position
    /// there. Otherwise the best remaining move would not be searched first.
    fn root_key(&self, board: &Position) -> u64 {
        board.hash() ^ (self.excluded.len() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
    }

    /// Searches the root position to `depth`, first in a small window around `guess`.
    fn search_root(&mut self, board: &Position, depth: i32, guess: i32) -> i32 {
        let mut window = params::window();
        let (mut alpha, mut beta) =
            if depth >= 5 { (guess - window, guess + window) } else { (-INF, INF) };
        loop {
            let v = self.pvs(board, depth, alpha.max(-INF), beta.min(INF), 0, false);
            if self.stopped {
                return v;
            }
            window *= 3;
            if v <= alpha && alpha > -INF {
                alpha = if window > 1000 { -INF } else { v - window };
            } else if v >= beta && beta < INF {
                beta = if window > 1000 { INF } else { v + window };
            } else {
                return v;
            }
        }
    }

    /// The best moves after `best`, one for each of `scores`: each search leaves out the
    /// moves found before it. Updates the scores, and returns the lines it finished.
    fn other_lines(
        &mut self,
        board: &Position,
        depth: i32,
        best: Move,
        scores: &mut [i32],
    ) -> Vec<(Move, i32)> {
        let excluded = self.excluded.len();
        let mut lines = Vec::new();
        let mut last = best;
        for score in scores {
            self.excluded.push(last);
            self.root_best = None;
            let value = self.search_root(board, depth, *score);
            let Some(mv) = self.root_best.filter(|_| !self.stopped) else { break };
            *score = value;
            lines.push((mv, value));
            last = mv;
        }
        self.excluded.truncate(excluded);
        lines
    }

    /// The share of the nodes in this search that went into one move of the root position.
    fn effort(&self, mv: Move) -> f64 {
        let nodes = self.root_nodes.iter().find(|(m, _)| *m == mv).map_or(0, |(_, n)| *n);
        nodes as f64 / self.nodes.max(1) as f64
    }

    /// Prints a line that starts with `mv`, with its number if there are more.
    fn report(
        &self,
        board: &Position,
        depth: i32,
        number: Option<usize>,
        mv: Move,
        score: i32,
        elapsed: Duration,
    ) {
        let number = number.map_or(String::new(), |n| format!(" multipv {n}"));
        let score = if score.abs() > MATE_BOUND {
            let plies = MATE - score.abs();
            format!("mate {}", (plies + 1) / 2 * score.signum())
        } else {
            format!("cp {score}")
        };
        let nps = (self.nodes as f64 / elapsed.as_secs_f64().max(1e-6)) as u64;
        let mut pv = String::new();
        let mut b = board.clone();
        let mut next = Some(mv);
        for _ in 0..depth {
            let Some(mv) = next.filter(|&m| b.is_legal(m)) else { break };
            pv += &format!(" {mv}");
            b.play(mv);
            next = self.tt.load(b.hash()).and_then(|e| e.mv);
        }
        println!(
            "info depth {depth}{number} score {score} nodes {} nps {nps} time {} pv{pv}",
            self.nodes,
            elapsed.as_millis()
        );
    }

    /// Whether the opponent has not moved yet. The clock starts when it has, and a search
    /// that is `ready` by then has no time left.
    fn is_pondering(&mut self) -> bool {
        let Some(&hit) = self.pondering.as_ref().and_then(|hit| hit.get()) else {
            return self.pondering.is_some();
        };
        self.pondering = None;
        let hard = self.hard.map(|hard| ponder_deadline(self.start, hit, hard));
        self.deadline = if self.ready { Some(hit) } else { hard };
        false
    }

    fn out_of_time(&mut self) -> bool {
        if !self.stopped && (self.nodes & 1023 == 0 || self.nodes >= self.node_limit) {
            self.is_pondering();
            self.stopped = self.nodes >= self.node_limit
                || self.stop.load(Ordering::Relaxed)
                || self.deadline.is_some_and(|d| Instant::now() >= d);
        }
        self.stopped
    }

    fn is_repetition(&self, board: &Position) -> bool {
        let key = board.hash();
        // `path` ends with the parent position, so same-side positions start two from the end.
        self.path
            .iter()
            .rev()
            .take(board.halfmove_clock() as usize)
            .skip(1)
            .step_by(2)
            .any(|&k| k == key)
    }

    /// Whether the table move is much better than every other move: a shallower
    /// search without it stays well below its table score. The idea is described on
    /// <https://www.chessprogramming.org/Singular_Extensions>.
    ///
    /// Must be called before the position is added to `path`.
    fn is_singular(&mut self, board: &Position, entry: Entry, depth: i32, ply: usize) -> bool {
        let score = entry.score as i32;
        if entry.mv.is_none()
            || depth < 8
            || (entry.depth as i32) < depth - 3
            || entry.bound == Bound::Upper
            || score.abs() >= MATE_BOUND
        {
            return false;
        }
        let bound = score - params::singular();
        self.left_out = entry.mv;
        let others = self.pvs(board, (depth - 1) / 2, bound - 1, bound, ply, false);
        !self.stopped && others < bound
    }

    fn pvs(
        &mut self,
        board: &Position,
        mut depth: i32,
        mut alpha: i32,
        mut beta: i32,
        ply: usize,
        null_ok: bool,
    ) -> i32 {
        // Taken here, so it applies to this position and not to those after it.
        let excluded = self.left_out.take();
        let in_check = !board.checkers().is_empty();
        // Cleared before any early return, so no entry from another line is left here.
        self.evals[ply] = None;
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
                let mated = in_check && board.legal_moves().is_empty();
                return if mated { ply as i32 - MATE } else { 0 };
            }
            if ply >= MAX_PLY {
                return self.evaluator.evaluate(board, ply);
            }
            alpha = alpha.max(ply as i32 - MATE);
            beta = beta.min(MATE - ply as i32 - 1);
            if alpha >= beta {
                return alpha;
            }
        }

        let pv_node = beta - alpha > 1;
        let key = if ply == 0 { self.root_key(board) } else { board.hash() };
        let mut tt_move = None;
        // The table is about the position with all its moves, so a search without
        // one of them neither reads its entry nor stores one.
        let entry = if excluded.is_none() { self.tt.load(key) } else { None };
        if let Some(entry) = entry {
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
        if tt_move.is_none() && depth >= 5 && ply > 0 && excluded.is_none() {
            depth -= 1;
        }

        let us = board.side_to_move();
        // In check, the evaluation is not used. Leaving it out also saves the update of the
        // network's hidden values.
        let (mut raw_eval, mut eval) = (0, 0);
        if !in_check {
            raw_eval = self.evaluator.evaluate(board, ply);
            eval = raw_eval + self.corrections.get(board);
            self.evals[ply] = Some(eval);
        }
        let improving = is_improving(&self.evals, ply);
        // For pruning, a search that contradicts the evaluation knows better, even a
        // shallow one (an idea described by the author of Facón on TalkChess, October 2026).
        // What is learned and compared with other plies stays the evaluation.
        let estimate = match entry {
            Some(entry) if !in_check => {
                let s = from_tt(entry.score as i32, ply);
                if corrects(s, entry.bound, eval) { s } else { eval }
            }
            _ => eval,
        };
        // These judge the position as a whole, so they say nothing about the other
        // moves when one is excluded.
        if !pv_node && !in_check && beta.abs() < MATE_BOUND && excluded.is_none() {
            // Razoring: so far behind that only captures could help.
            if depth <= 2 && estimate + params::razoring() * depth <= alpha {
                let q = self.quiesce(board, alpha, alpha + 1, ply);
                if q <= alpha {
                    return q;
                }
            }
            // Reverse futility: far enough ahead that a quiet move will hold beta.
            // Being ahead and still improving is safer, so it needs less.
            let margin =
                if improving { params::reverse_futility_improving() } else { params::reverse_futility() };
            if depth <= 6 && estimate - margin * depth >= beta {
                return estimate;
            }
            // Null move: if passing still beats beta, a real move will too.
            // Skipped in pawn endings, where zugzwang is common.
            let heavy = board.colors(us)
                & !(board.pieces(Piece::Pawn) | board.pieces(Piece::King));
            if null_ok && depth >= 3 && estimate >= beta && !heavy.is_empty() {
                if let Some(next) = board.null_move() {
                    let r = (params::null_move_100() + params::null_move_depth_100() * depth) / 100;
                    self.path.push(board.hash());
                    self.played[ply] = None;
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

        // ProbCut: if a good capture beats beta by a lot in a shallower search, the full
        // search would very likely beat beta too (Michael Buro, "ProbCut: An Effective
        // Selective Extension of the Alpha-Beta Algorithm", 1995).
        let high = beta + PROBCUT_MARGIN;
        let unlikely = entry.is_some_and(|e| {
            e.depth as i32 >= depth - 3 && e.bound != Bound::Lower && from_tt(e.score as i32, ply) < high
        });
        if !pv_node && !in_check && depth >= 5 && beta.abs() < MATE_BOUND && excluded.is_none() && !unlikely
        {
            let score = self.probcut(board, depth, high, tt_move, ply);
            if self.stopped {
                return 0;
            }
            if let Some(score) = score {
                return score;
            }
        }

        // This node's moves are `self.moves[first..end]`. The nodes below it add theirs
        // after them, and take them off again.
        let first = self.moves.len();
        board.generate_moves(|set| self.moves.extend(set.moves().map(|mv| (0, mv))));
        if ply == 0 && !self.excluded.is_empty() {
            self.moves.retain(|(_, mv)| !self.excluded.contains(mv));
        }
        if self.moves.len() == first {
            return if in_check { ply as i32 - MATE } else { 0 };
        }
        if let Some(i) = self.moves[first..].iter().position(|&(_, mv)| Some(mv) == excluded) {
            self.moves.remove(first + i);
            if self.moves.len() == first {
                // Not mate or stalemate: the excluded move is the only one.
                return alpha;
            }
        }
        let end = self.moves.len();
        // Singular extension. Not in check, which is extended already: so no move
        // gets a deeper search than its parent had. The limit on `ply` stops long
        // forced lines from keeping their full depth.
        let extend = match entry {
            Some(entry) if ply > 0 && !in_check && (ply as i32) < 2 * self.root_depth => {
                self.is_singular(board, entry, depth, ply)
            }
            _ => false,
        };
        if self.stopped {
            self.moves.truncate(first);
            return 0;
        }
        self.score_new_moves(board, first, tt_move, ply);

        let old_alpha = alpha;
        let mut best = -INF;
        let mut best_move = None;
        let first_quiet = self.quiets.len();
        self.path.push(board.hash());
        for i in 0..end - first {
            let (score, mv) = pick(&mut self.moves[first..end], i);
            let quiet = !board.is_capture(mv) && mv.promotion.is_none();
            let mut next = board.clone();
            next.play(mv);
            self.tt.prefetch(next.hash());
            let gives_check = !next.checkers().is_empty();

            if quiet && !pv_node && !in_check && !gives_check && best > -MATE_BOUND {
                // Late quiet moves at low depth, or quiet moves in a hopeless
                // position, very rarely change the result.
                let limit =
                    (params::late_moves_100() + params::late_moves_depth_100() * depth * depth) / 100;
                let limit = if improving { limit } else { limit / 2 };
                if depth <= 4 && (self.quiets.len() - first_quiet) as i32 > limit {
                    continue;
                }
                if depth <= 5 && estimate + params::futility() + params::futility_depth() * depth <= alpha {
                    continue;
                }
            }

            // Moves that lose material by static exchange, at low depth.
            if !pv_node && !in_check && !gives_check && i > 0 && depth <= 6 && best > -MATE_BOUND {
                let loss = if quiet { params::quiet_loss() } else { params::capture_loss() };
                if score < CAPTURE && see(board, mv) < -loss * depth {
                    continue;
                }
            }

            self.played[ply] = moved(board, mv);
            let nodes_before = self.nodes;
            let mut s;
            if i == 0 {
                // The table move comes first, unless it belongs to another position.
                let extension = (extend && Some(mv) == tt_move) as i32;
                s = -self.pvs(&next, depth - 1 + extension, -beta, -alpha, ply + 1, true);
            } else {
                // Late move reductions.
                let mut r = 0;
                if quiet && depth >= 3 && i >= 3 && !in_check {
                    let (base, divisor) = (params::reduction_100(), params::reduction_divisor_100());
                    let logs = (depth as f32).ln() * (i as f32).ln();
                    r = (base as f32 / 100.0 + logs / (divisor as f32 / 100.0)) as i32;
                    r -= pv_node as i32 + gives_check as i32;
                    r += !improving as i32;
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
            if ply == 0 {
                let spent = self.nodes - nodes_before;
                self.root_nodes.iter_mut().filter(|(m, _)| *m == mv).for_each(|(_, n)| *n += spent);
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
                        // Without the excluded move, the bound is a lower one, so
                        // beating it does not make a move good.
                        if quiet && excluded.is_none() {
                            let quiets = std::mem::take(&mut self.quiets);
                            self.reward(board, mv, &quiets[first_quiet..], depth, ply);
                            self.quiets = quiets;
                        }
                        break;
                    }
                }
            }
            if quiet {
                self.quiets.push(mv);
            }
        }
        self.path.pop();
        self.moves.truncate(first);
        self.quiets.truncate(first_quiet);
        if self.stopped {
            return 0;
        }
        if excluded.is_some() {
            return best;
        }

        let bound = if best >= beta {
            Bound::Lower
        } else if best > old_alpha {
            Bound::Exact
        } else {
            Bound::Upper
        };
        // The evaluation is meant for quiet positions, so a capture that changes the score
        // says nothing about it. Nor does a search without some of the root moves.
        let quiet = best_move.is_none_or(|mv| !board.is_capture(mv) && mv.promotion.is_none());
        let all_moves = ply > 0 || self.excluded.is_empty();
        if !in_check && quiet && all_moves && corrects(best, bound, eval) {
            // Compared with the evaluation without correction: otherwise the average would
            // go back to zero as soon as the correction is right.
            self.corrections.learn(board, best - raw_eval, depth);
        }

        self.tt.store(key, Entry {
            mv: best_move.or(tt_move),
            score: to_tt(best, ply) as i16,
            depth: depth.min(127) as i8,
            bound,
        });
        best
    }

    /// Tries the captures that lose no material, first in the quiescence search and then 4 plies
    /// shallower than `depth`. The score of the first that reaches `high`, if any.
    fn probcut(
        &mut self,
        board: &Position,
        depth: i32,
        high: i32,
        tt_move: Option<Move>,
        ply: usize,
    ) -> Option<i32> {
        let first = self.moves.len();
        add_noisy_moves(board, &mut self.moves);
        let end = self.moves.len();
        self.score_new_moves(board, first, tt_move, ply);
        self.path.push(board.hash());
        let mut found = None;
        for i in 0..end - first {
            let (score, mv) = pick(&mut self.moves[first..end], i);
            if score < 0 {
                break;
            }
            if score == HASH_MOVE && loses_material(board, mv) {
                continue;
            }
            let mut next = board.clone();
            next.play(mv);
            self.tt.prefetch(next.hash());
            self.played[ply] = moved(board, mv);
            let mut s = -self.quiesce(&next, -high, -high + 1, ply + 1);
            if s >= high && !self.stopped {
                s = -self.pvs(&next, depth - 4, -high, -high + 1, ply + 1, true);
            }
            if self.stopped {
                break;
            }
            if s >= high {
                self.tt.store(board.hash(), Entry {
                    mv: Some(mv),
                    score: to_tt(s, ply) as i16,
                    depth: (depth - 3).min(127) as i8,
                    bound: Bound::Lower,
                });
                found = Some(s);
                break;
            }
        }
        self.path.pop();
        self.moves.truncate(first);
        found
    }

    /// Resolves captures so the static evaluation is never taken mid-exchange.
    fn quiesce(&mut self, board: &Position, mut alpha: i32, beta: i32, ply: usize) -> i32 {
        self.nodes += 1;
        if self.out_of_time() {
            return 0;
        }
        if insufficient_material(board) {
            return 0;
        }
        let in_check = !board.checkers().is_empty();
        if ply >= MAX_PLY {
            return self.evaluator.evaluate(board, ply);
        }
        // Any stored result is at least as deep as this search: use it when
        // it is conclusive, and try its move first.
        let mut tt_move = None;
        if let Some(entry) = self.tt.load(board.hash()) {
            tt_move = entry.mv;
            let s = from_tt(entry.score as i32, ply);
            let pv_node = beta - alpha > 1;
            if !pv_node
                && match entry.bound {
                    Bound::Exact => true,
                    Bound::Lower => s >= beta,
                    Bound::Upper => s <= alpha,
                }
            {
                return s;
            }
        }
        let mut best = -INF;
        let first = self.moves.len();
        if in_check {
            board.generate_moves(|set| self.moves.extend(set.moves().map(|mv| (0, mv))));
            if self.moves.len() == first {
                return ply as i32 - MATE;
            }
        } else {
            best = self.evaluator.evaluate(board, ply) + self.corrections.get(board);
            if best >= beta {
                return best;
            }
            alpha = alpha.max(best);
            add_noisy_moves(board, &mut self.moves);
        }
        let end = self.moves.len();
        self.score_new_moves(board, first, tt_move, ply);
        for i in 0..end - first {
            let (score, mv) = pick(&mut self.moves[first..end], i);
            if !in_check {
                // Only losing captures are left.
                if score < 0 {
                    break;
                }
                if score == HASH_MOVE && loses_material(board, mv) {
                    continue;
                }
            }
            let mut next = board.clone();
            next.play(mv);
            self.tt.prefetch(next.hash());
            self.played[ply] = moved(board, mv);
            let s = -self.quiesce(&next, -beta, -alpha, ply + 1);
            if self.stopped {
                best = 0;
                break;
            }
            if s > best {
                best = s;
                alpha = alpha.max(s);
                if alpha >= beta {
                    break;
                }
            }
        }
        self.moves.truncate(first);
        best
    }

    /// The opponent's last move and our own move before it, as seen from `ply`.
    /// Moves from before the search are not known.
    fn earlier(&self, ply: usize) -> [Played; 2] {
        [1, 2].map(|back| ply.checked_sub(back).and_then(|p| self.played[p]))
    }

    fn reward(&mut self, board: &Position, mv: Move, tried: &[Move], depth: i32, ply: usize) {
        if self.killers[ply][0] != Some(mv) {
            self.killers[ply][1] = self.killers[ply][0];
            self.killers[ply][0] = Some(mv);
        }
        let bonus = (depth * depth * params::history()).min(params::history_limit());
        let us = board.side_to_move();
        let earlier = self.earlier(ply);
        let mut update = |m: Move, delta: i32| {
            let h = &mut self.history[us as usize][m.from.index()][m.to.index()];
            *h = adjusted(*h, delta);
            let piece = board.piece_on(m.from).unwrap();
            for (table, earlier) in self.continuation.iter_mut().zip(earlier) {
                table.update(us, earlier, (piece, m.to), delta);
            }
        };
        update(mv, bonus);
        for &m in tried {
            update(m, -bonus);
        }
    }

    /// Scores the moves from `first` on in `self.moves`.
    fn score_new_moves(&mut self, board: &Position, first: usize, tt_move: Option<Move>, ply: usize) {
        let mut moves = std::mem::take(&mut self.moves);
        self.score_moves(board, &mut moves[first..], tt_move, ply);
        self.moves = moves;
    }

    fn score_moves(
        &self,
        board: &Position,
        moves: &mut [(i32, Move)],
        tt_move: Option<Move>,
        ply: usize,
    ) {
        let us = board.side_to_move();
        let [last, own] = self.earlier(ply);
        let after = [self.continuation[0].after(us, last), self.continuation[1].after(us, own)];
        for (score, mv) in moves {
            let mv = *mv;
            *score = if Some(mv) == tt_move {
                HASH_MOVE
            } else if board.is_capture(mv) || mv.promotion == Some(Piece::Queen) {
                let attacker = board.piece_on(mv.from).unwrap();
                let gain = victim_value(board, mv) * 16 - attacker as i32
                    + mv.promotion.map_or(0, |p| PIECE_VALUE[p as usize]);
                if loses_material(board, mv) { gain - CAPTURE } else { gain + CAPTURE }
            } else if self.killers[ply][0] == Some(mv) {
                90_000
            } else if self.killers[ply][1] == Some(mv) {
                80_000
            } else {
                let piece = board.piece_on(mv.from).unwrap();
                self.history[us as usize][mv.from.index()][mv.to.index()]
                    + after
                        .iter()
                        .flatten()
                        .map(|scores| scores[piece as usize][mv.to.index()] as i32)
                        .sum::<i32>()
            };
        }
    }
}

fn moved(board: &Position, mv: Move) -> Played {
    board.piece_on(mv.from).map(|piece| (piece, mv.to))
}

/// Is the side to move better off than at its previous turn, two plies earlier?
/// If it was in check then, its turn before that counts instead. A side in check
/// is not improving. With nothing to compare with (near the root, or after a
/// series of checks) the answer is yes, so that late moves are not cut without
/// a reason. The idea is described on chessprogramming.org ("Improving").
fn is_improving(evals: &[Option<i32>], ply: usize) -> bool {
    let Some(now) = evals[ply] else { return false };
    let earlier = |plies: usize| ply.checked_sub(plies).and_then(|p| evals[p]);
    earlier(2).or_else(|| earlier(4)).is_none_or(|before| now > before)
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
fn pick(moves: &mut [(i32, Move)], i: usize) -> (i32, Move) {
    let (mut best, (mut best_score, _)) = (i, moves[i]);
    for (j, &(score, _)) in moves.iter().enumerate().skip(i + 1) {
        if score > best_score {
            (best, best_score) = (j, score);
        }
    }
    moves.swap(i, best);
    moves[i]
}

/// Adds the captures and queen promotions to `moves`, with a score of zero.
fn add_noisy_moves(board: &Position, moves: &mut Vec<(i32, Move)>) {
    let enemies = board.colors(!board.side_to_move());
    let mut pawn_targets = enemies | BitBoard::rank(0) | BitBoard::rank(7);
    if let Some(sq) = board.en_passant() {
        pawn_targets |= BitBoard::from_square(sq);
    }
    board.generate_moves(|mut set| {
        set.to &= if set.piece == Piece::Pawn { pawn_targets } else { enemies };
        let noisy = set.moves().filter(|m| matches!(m.promotion, None | Some(Piece::Queen)));
        moves.extend(noisy.map(|mv| (0, mv)));
    });
}

fn victim_value(board: &Position, mv: Move) -> i32 {
    if !board.is_capture(mv) {
        return 0;
    }
    PIECE_VALUE[board.piece_on(mv.to).unwrap_or(Piece::Pawn) as usize]
}

/// Whether the static exchange evaluation of a move is negative.
fn loses_material(board: &Position, mv: Move) -> bool {
    let attacker = board.piece_on(mv.from).unwrap();
    // Taking a piece worth at least as much is never bad, even if it is taken back.
    victim_value(board, mv) < PIECE_VALUE[attacker as usize] && see(board, mv) < 0
}

/// Static exchange evaluation: material won by `mv` if both sides keep
/// recapturing on the target square with their least valuable piece.
fn see(board: &Position, mv: Move) -> i32 {
    let mut gain = [0i32; 34];
    let mut depth = 0;
    let mut side = board.side_to_move();
    let mut from = mv.from;
    let mut piece = board.piece_on(from).unwrap();
    let mut occ = board.occupied();
    if board.is_en_passant(mv) {
        occ ^= BitBoard::from_square(Square::new(mv.to.file(), mv.from.rank()));
    }
    gain[0] = victim_value(board, mv);
    loop {
        depth += 1;
        gain[depth] = PIECE_VALUE[piece as usize] - gain[depth - 1];
        if gain[depth].max(-gain[depth - 1]) < 0 {
            break;
        }
        occ ^= BitBoard::from_square(from);
        side = !side;
        let available = board.attackers(mv.to, occ) & occ & board.colors(side);
        let Some(next) = Piece::ALL
            .into_iter()
            .find_map(|p| (available & board.pieces(p)).first().map(|sq| (p, sq)))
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
    fn improving_compares_with_our_previous_turn() {
        // The opponent's evaluations, at the odd plies, never matter.
        assert!(is_improving(&[Some(10), Some(500), Some(11)], 2));
        assert!(!is_improving(&[Some(10), Some(-500), Some(10)], 2));
        assert!(!is_improving(&[Some(10), Some(-500), Some(9)], 2));
        // Two plies earlier comes before four plies earlier.
        assert!(!is_improving(&[Some(0), None, Some(50), None, Some(20)], 4));
        // In check two plies earlier: compare with four plies earlier.
        assert!(is_improving(&[Some(10), Some(0), None, Some(0), Some(20)], 4));
        assert!(!is_improving(&[Some(30), Some(0), None, Some(0), Some(20)], 4));
        // In check now.
        assert!(!is_improving(&[Some(10), Some(0), None], 2));
        assert!(!is_improving(&[None], 0));
        // Nothing to compare with.
        assert!(is_improving(&[Some(-300)], 0));
        assert!(is_improving(&[Some(0), Some(-300)], 1));
        assert!(is_improving(&[None, Some(0), Some(-300)], 2));
        assert!(is_improving(&[None, Some(0), None, Some(0), Some(-300)], 4));
        // Deeper entries, left from other lines, are not read.
        assert!(is_improving(&[Some(0), Some(0), Some(5), Some(0), Some(900)], 2));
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
    fn pondering_has_no_time_limit() {
        // An ordinary position, and one with a single legal move.
        for fen in ["4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1", "k7/8/8/8/8/1b6/r7/K6R w - - 0 1"] {
            let mut s = Searcher::new(16, Arc::default());
            let limits = Limits {
                clock: Some((Duration::from_millis(1), Duration::ZERO)),
                nodes: Some(100_000),
                ponderhit: Some(Arc::default()),
                ..Default::default()
            };
            let board: Position = fen.parse().unwrap();
            assert_eq!(board.legal_moves().len() == 1, fen.starts_with('k'));
            s.search(&board, &[], &limits).unwrap();
            assert!(s.ready && s.nodes >= 100_000, "{fen}: {}", s.nodes);
        }
    }

    #[test]
    fn the_clock_starts_at_ponderhit() {
        let mut s = Searcher::new(1, Arc::default());
        let (second, hard) = (Duration::from_secs(1), Duration::from_secs(3));
        let hit = s.start + second;
        for (ready, deadline) in [(false, s.start + hard), (true, hit)] {
            let message = Arc::new(OnceLock::new());
            (s.hard, s.deadline, s.ready) = (Some(hard), None, ready);
            s.pondering = Some(message.clone());
            assert!(s.is_pondering() && s.deadline.is_none());
            message.set(hit).unwrap();
            assert!(!s.is_pondering());
            assert_eq!(s.deadline, Some(deadline));
        }
    }

    #[test]
    fn a_ponderhit_before_the_search_starts_counts() {
        let mut s = Searcher::new(16, Arc::default());
        let limits = Limits {
            clock: Some((Duration::from_millis(100), Duration::ZERO)),
            ponderhit: Some(Arc::new(Instant::now().into())),
            ..Default::default()
        };
        // It would go on almost forever if the message was lost.
        assert!(s.search(&Position::default(), &[], &limits).is_some());
        assert!(s.deadline.is_some());
    }

    #[test]
    fn expects_a_legal_reply() {
        let mut s = Searcher::new(16, Arc::default());
        let limits = Limits { depth: Some(6), ..Default::default() };
        let mut board = Position::default();
        let (mv, _) = s.search(&board, &[], &limits).unwrap();
        board.play(mv);
        assert!(board.is_legal(s.reply().unwrap()));
        // Mate leaves no reply, and the one from the last search is forgotten.
        let board = "6k1/5ppp/8/8/8/8/8/R3K3 w - - 0 1".parse().unwrap();
        s.search(&board, &[], &limits).unwrap();
        assert_eq!(s.reply(), None);
    }

    #[test]
    fn no_moves_returns_none() {
        let board = "7k/5Q2/6K1/8/8/8/8/8 b - - 0 1".parse().unwrap();
        let mut s = Searcher::new(1, Arc::default());
        assert!(s.search(&board, &[], &Limits::default()).is_none());
    }

    #[test]
    fn continuation_history_depends_on_the_earlier_moves() {
        let mut s = Searcher::new(1, Arc::default());
        let board = Position::default();
        let [good, bad] = ["g1f3", "a2a3"].map(|m| m.parse().unwrap());
        let score_at = |s: &Searcher, mv, ply| {
            let mut moves = [(0, mv)];
            s.score_moves(&board, &mut moves, None, ply);
            moves[0].0
        };
        let score = |s: &Searcher, mv| score_at(s, mv, 2);
        let last = Some((Piece::Pawn, "e5".parse().unwrap()));
        let own = Some((Piece::Pawn, "e4".parse().unwrap()));

        // For a cutoff at depth 5.
        let bonus = 25 * params::history();
        assert!(bonus < params::history_limit());
        s.played[..2].copy_from_slice(&[own, last]);
        s.reward(&board, good, &[bad], 5, 2);
        s.killers = [[None; 2]; MAX_PLY + 1];
        assert_eq!((score(&s, good), score(&s, bad)), (3 * bonus, -3 * bonus));
        // One of the earlier moves is another one, or a null move.
        s.played[1] = Some((Piece::Knight, "e5".parse().unwrap()));
        assert_eq!(score(&s, good), 2 * bonus);
        s.played[..2].copy_from_slice(&[None, last]);
        assert_eq!(score(&s, good), 2 * bonus);
        // After a null move and at the root, only the ordinary history counts,
        // and only it is updated.
        s.played[..2].copy_from_slice(&[None, None]);
        assert_eq!(score(&s, good), bonus);
        assert_eq!(score_at(&s, good, 0), bonus);
        s.reward(&board, good, &[], 5, 2);
        s.killers = [[None; 2]; MAX_PLY + 1];
        let ordinary = score(&s, good);
        s.played[..2].copy_from_slice(&[own, last]);
        assert_eq!(score(&s, good), ordinary + 2 * bonus);

        s.new_game();
        assert_eq!(score(&s, good), 0);
    }

    #[test]
    fn quiet_scores_stay_between_captures_and_killers() {
        let mut s = Searcher::new(1, Arc::default());
        let board = Position::default();
        let [good, bad] = ["g1f3", "a2a3"].map(|m| m.parse().unwrap());
        s.played[0] = Some((Piece::Pawn, "e4".parse().unwrap()));
        s.played[1] = Some((Piece::Pawn, "e5".parse().unwrap()));
        for _ in 0..1000 {
            s.reward(&board, good, &[bad], 20, 2);
        }
        s.killers = [[None; 2]; MAX_PLY + 1];
        let mut scores = [(0, good), (0, bad)];
        s.score_moves(&board, &mut scores, None, 2);
        assert!((40_000..=3 * HISTORY_MAX).contains(&scores[0].0), "{scores:?}");
        assert!((-3 * HISTORY_MAX..=-40_000).contains(&scores[1].0), "{scores:?}");
    }

    /// A searcher that is ready to call `pvs` directly.
    fn at_depth(root_depth: i32) -> Searcher {
        let mut s = Searcher::new(16, Arc::default());
        s.root_depth = root_depth;
        s
    }

    #[test]
    fn excluded_search_leaves_out_the_move_and_the_table_entry() {
        // The queen can be taken for nothing.
        let board: Position = "4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1".parse().unwrap();
        let take: Move = "d1d5".parse().unwrap();
        let mut s = at_depth(6);
        let with = s.pvs(&board, 6, -INF, INF, 1, true);
        let data = |s: &Searcher| {
            let e = s.tt.load(board.hash()).unwrap();
            (e.mv, e.score, e.depth, e.bound == Bound::Exact)
        };
        let before = data(&s);
        assert_eq!(before.0, Some(take));

        s.killers = [[None; 2]; MAX_PLY + 1];
        s.left_out = Some(take);
        let without = s.pvs(&board, 6, -INF, INF, 1, true);
        assert!(without < with - 300, "{without} {with}");
        assert_ne!(s.played[1], Some((Piece::Rook, take.to)));
        assert_eq!(s.killers[1], [None; 2]);
        assert!(data(&s) == before);
        assert!(s.left_out.is_none() && s.path.is_empty());

        // Nor does it store an entry where there was none.
        let mut s = at_depth(6);
        s.left_out = Some(take);
        s.pvs(&board, 6, -INF, INF, 1, true);
        assert!(s.tt.load(board.hash()).is_none());
    }

    #[test]
    fn singular_moves() {
        let mut s = at_depth(8);
        let entry = |mv: &str, score| Entry {
            mv: Some(mv.parse().unwrap()),
            score,
            depth: 8,
            bound: Bound::Lower,
        };
        // Taking the queen is much better than anything else.
        let board: Position = "4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1".parse().unwrap();
        let good = entry("d1d5", 400);
        assert!(s.is_singular(&board, good, 8, 1));
        // Too shallow, too old, only an upper bound, or a mate score.
        assert!(!s.is_singular(&board, good, 7, 1));
        assert!(!s.is_singular(&board, Entry { depth: 4, ..good }, 8, 1));
        assert!(!s.is_singular(&board, Entry { bound: Bound::Upper, ..good }, 8, 1));
        assert!(!s.is_singular(&board, entry("d1d5", (MATE - 5) as i16), 8, 1));
        // Many moves are about as good as the table move.
        assert!(!s.is_singular(&Position::default(), entry("e2e4", 0), 8, 1));
        // The only legal move is singular, and leaving it out is not stalemate.
        let board: Position = "7k/8/8/8/8/1r6/7p/K7 w - - 0 1".parse().unwrap();
        assert_eq!(board.legal_moves().len(), 1);
        assert!(s.is_singular(&board, entry("a1a2", -900), 8, 1));
    }

    #[test]
    fn corrections_follow_the_results_up_to_a_limit() {
        let mut c = Corrections::new();
        let board = Position::default();
        let entries = |c: &Corrections| {
            let (side, places) = Corrections::index(&board);
            [0, 1, 2].map(|table| c.0[table][side][places[table]])
        };
        assert_eq!(c.get(&board), 0);
        // Towards the difference in every table, and faster after a deeper search.
        c.learn(&board, 40, 3);
        let shallow = entries(&c);
        c.clear();
        c.learn(&board, 40, 10);
        assert!(entries(&c).iter().zip(shallow).all(|(&deep, shallow)| deep > shallow && shallow > 0));
        for _ in 0..1000 {
            c.learn(&board, 40, 10);
        }
        let near_40 = |c: &Corrections| entries(c).iter().all(|e| (39 * 256..=40 * 256).contains(e));
        assert!(near_40(&c), "{:?}", entries(&c));
        assert!((39..=40).contains(&c.get(&board)), "{}", c.get(&board));
        // One large surprise, even from the deepest search, moves the averages by at most a
        // quarter of the way to their limit, here from 40 to 5. Many reach the limit.
        c.learn(&board, -20_000, 100);
        assert!((4..=5).contains(&c.get(&board)), "{}", c.get(&board));
        for sign in [-1, 1] {
            for _ in 0..1000 {
                c.learn(&board, sign * 20_000, 100);
            }
            assert!(entries(&c).iter().all(|&e| e as i32 * sign > 99 * Corrections::UNIT));
            assert_eq!(c.get(&board), sign * CORRECTION_MAX);
        }
    }

    #[test]
    fn corrections_are_shared_by_the_same_pawns_or_pieces() {
        let mut c = Corrections::new();
        let board = Position::default();
        for _ in 0..1000 {
            c.learn(&board, 60, 10);
        }
        // What the position after these moves gets: about 20 for each table that it shares.
        let shared = |moves: &str| {
            let mut other = board.clone();
            moves.split(' ').for_each(|mv| other.play(mv.parse().unwrap()));
            let tables = (c.get(&other) + 1) / 20;
            assert!((0..=1).contains(&(tables * 20 - c.get(&other))), "{moves} {}", c.get(&other));
            tables
        };
        assert_eq!(shared("g1f3 g8f6 f3g1 f6g8"), 3);
        // The same pawns, and one side with the same pieces.
        assert_eq!(shared("g1f3 g8f6 f3g1 f6h5"), 2);
        // Only the pawns, only the pieces of both sides, and only those of one side.
        assert_eq!(shared("g1f3 g8f6"), 1);
        assert_eq!(shared("e2e4 e7e5"), 2);
        assert_eq!(shared("e2e4 g8f6"), 1);
        // Nothing, and the other side to move.
        assert_eq!(shared("e2e4 g8f6 g1f3 h7h6"), 0);
        assert_eq!(shared("g1f3 g8f6 f3g1"), 0);
    }

    #[test]
    fn only_results_that_contradict_the_evaluation_correct_it() {
        assert!(corrects(50, Bound::Lower, 20) && !corrects(10, Bound::Lower, 20));
        assert!(corrects(10, Bound::Upper, 20) && !corrects(50, Bound::Upper, 20));
        assert!(corrects(10, Bound::Exact, 20) && corrects(50, Bound::Exact, 20));
        for bound in [Bound::Exact, Bound::Lower, Bound::Upper] {
            assert!(!corrects(MATE - 5, bound, 20) && !corrects(5 - MATE, bound, 20));
        }
    }

    /// Whether anything was learned.
    fn has_corrections(s: &Searcher) -> bool {
        s.corrections.0.iter().flatten().flatten().any(|&c| c != 0)
    }

    #[test]
    fn searches_learn_corrections_until_a_new_game() {
        let mut s = Searcher::new(1, Arc::default());
        s.set_threads(2);
        let limits = Limits { depth: Some(6), ..Default::default() };
        let board = Position::default();
        s.search(&board, &[], &limits).unwrap();
        assert!(has_corrections(&s));
        s.helpers[0].corrections.learn(&board, 50, 10);
        s.new_game();
        assert!(!has_corrections(&s) && !has_corrections(&s.helpers[0]));
        // A search of depth 1 without one of the root moves learns nothing.
        s.excluded = vec!["e2e4".parse().unwrap()];
        s.search(&board, &[], &Limits { depth: Some(1), ..Default::default() }).unwrap();
        assert!(!has_corrections(&s));
        s.excluded.clear();
        s.search(&board, &[], &Limits { depth: Some(1), ..Default::default() }).unwrap();
        assert!(has_corrections(&s));
    }

    #[test]
    fn pvs_uses_the_correction_and_learns_from_the_raw_evaluation() {
        let board: Position = "4k3/pppp4/8/8/8/8/PPPP4/4K3 w - - 0 1".parse().unwrap();
        for average in [-40, 40] {
            let mut s = at_depth(1);
            let raw = s.evaluator.evaluate(&board, 1);
            let filled = (average * Corrections::UNIT) as i16;
            s.corrections.0.iter_mut().flatten().for_each(|side| side.fill(filled));
            let score = s.pvs(&board, 1, -INF, INF, 1, true);
            assert_eq!(s.evals[1], Some(raw + average));

            let mut want = Corrections::new();
            want.0.iter_mut().flatten().for_each(|side| side.fill(filled));
            want.learn(&board, score - raw, 1);
            let (side, places) = Corrections::index(&board);
            for (table, i) in places.into_iter().enumerate() {
                assert_ne!(want.0[table][side][i], filled);
                assert_eq!(s.corrections.0[table][side][i], want.0[table][side][i]);
            }
        }
    }

    #[test]
    fn table_scores_replace_the_evaluation_for_pruning() {
        let board: Position = "4k3/pppp4/8/8/8/8/PPPP4/4K3 w - - 0 1".parse().unwrap();
        // The entry is too shallow to end the search on its own. Returns the evaluation, the
        // result with beta at a distance from it, and whether that took only one node.
        let search = |bound, score: fn(i32) -> i32, distance: i32| {
            let mut s = at_depth(3);
            let raw = s.evaluator.evaluate(&board, 1);
            s.tt.store(board.hash(), Entry { mv: None, score: score(raw) as i16, depth: 1, bound });
            let beta = raw + distance;
            let result = s.pvs(&board, 3, beta - 1, beta, 1, true);
            assert_eq!(s.evals[1], Some(raw));
            (raw, result, s.nodes == 1)
        };
        // Far above beta by the table, though not by the evaluation: reverse futility.
        for bound in [Bound::Exact, Bound::Lower] {
            let (raw, result, pruned) = search(bound, |raw| raw + 600, 300);
            assert!(pruned && result == raw + 600);
        }
        // Far above beta by the evaluation, though not by the table.
        for bound in [Bound::Exact, Bound::Upper] {
            assert!(!search(bound, |raw| raw - 600, -300).2);
        }
        // These bounds do not contradict the evaluation, and mate scores are left out.
        assert!(!search(Bound::Upper, |raw| raw + 600, 300).2);
        assert!(!search(Bound::Lower, |_| MATE - 5, 300).2);
        for (bound, score) in
            [(Bound::Lower, (|raw| raw - 600) as fn(i32) -> i32), (Bound::Upper, |_| 5 - MATE)]
        {
            let (raw, result, pruned) = search(bound, score, -300);
            assert!(pruned && result == raw);
        }
    }

    #[test]
    fn nothing_is_learned_in_check_or_from_captures() {
        for (fen, in_check) in [
            // The king has to step aside.
            ("4k3/pppp4/8/8/8/8/PPPP4/4K2r w - - 0 1", true),
            // The rook takes a free queen.
            ("4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1", false),
        ] {
            let board: Position = fen.parse().unwrap();
            assert_eq!(!board.checkers().is_empty(), in_check);
            let mut s = at_depth(1);
            let raw = s.evaluator.evaluate(&board, 1);
            // One ply deep: a check already extends the search by one.
            let score = s.pvs(&board, !in_check as i32, -INF, INF, 1, true);
            assert!(score != raw && score.abs() < MATE_BOUND, "{fen} {score} {raw}");
            assert!(!has_corrections(&s), "{fen}");
        }
    }

    #[test]
    fn corrected_evaluations_change_standing_pat_but_are_never_mate_scores() {
        // Nothing to capture, so quiescence returns the evaluation; the second one is
        // as one-sided as it gets.
        for fen in [
            "4k3/pppp4/8/8/8/8/PPPP4/4K3 w - - 0 1",
            "6nk/6pp/8/8/8/8/QQQQQQ2/KQQQ4 b - - 0 1",
        ] {
            let board: Position = fen.parse().unwrap();
            assert!(board.checkers().is_empty());
            let mut s = at_depth(1);
            let raw = s.evaluator.evaluate(&board, 1);
            assert_eq!(s.quiesce(&board, -INF, INF, 1), raw);
            for sign in [-1, 1] {
                s.corrections.0.iter_mut().flatten().for_each(|side| {
                    side.fill((sign * CORRECTION_MAX * Corrections::UNIT) as i16)
                });
                let score = s.quiesce(&board, -INF, INF, 1);
                assert_eq!(score, raw + sign * CORRECTION_MAX);
                assert!(score.abs() < MATE_BOUND);
            }
        }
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
    fn losing_captures_are_picked_last() {
        // The pawn takes a free pawn, the rook a protected knight.
        let board = "4k3/8/2p5/3n4/8/2p2p2/4P3/K2R4 w - - 0 1".parse().unwrap();
        let s = Searcher::new(1, Arc::default());
        let mut moves = ["d1d5", "a1b1", "e2f3"].map(|m| (0, m.parse().unwrap()));
        s.score_moves(&board, &mut moves, None, 0);
        let order = [0, 1, 2].map(|i| pick(&mut moves, i));
        assert_eq!(order.map(|(_, mv)| mv.to_string()), ["e2f3", "a1b1", "d1d5"]);
        assert!(order[0].0 > CAPTURE && order[2].0 < 0);
    }

    #[test]
    fn excluded_moves_are_left_out() {
        // Two rook moves give mate.
        let board: Position = "6k1/5ppp/8/8/8/8/8/RR4K1 w - - 0 1".parse().unwrap();
        let mut s = Searcher::new(1, Arc::default());
        let limits = Limits { depth: Some(5), ..Default::default() };
        let mut found = Vec::new();
        for _ in 0..3 {
            let (mv, score) = s.search(&board, &[], &limits).unwrap();
            assert_eq!(s.finished(), Some((5, mv, score)));
            found.push((mv.to_string(), score == MATE - 1));
            s.excluded.push(mv);
        }
        found[..2].sort();
        assert_eq!(found[..2], [("a1a8".to_string(), true), ("b1b8".to_string(), true)]);
        assert!(!found[2].1);
        s.excluded = board.legal_moves();
        assert!(s.search(&board, &[], &limits).is_none());
    }

    #[test]
    fn shows_several_lines() {
        let board: Position = "6k1/5ppp/8/8/8/8/8/RR4K1 w - - 0 1".parse().unwrap();
        let mut s = Searcher::new(1, Arc::default());
        let limits = Limits { depth: Some(6), ..Default::default() };
        s.lines = 3;
        let (best, score) = s.search(&board, &[], &limits).unwrap();
        assert_eq!(score, MATE - 1);
        assert!(s.excluded.is_empty());
        let mut scores = [0; 40];
        let others = s.other_lines(&board, 5, best, &mut scores);
        // Every move once, the other mate first. No line for moves that do not exist.
        let mut moves: Vec<String> = others.iter().map(|(mv, _)| mv.to_string()).collect();
        assert_eq!(others[0].1, MATE - 1);
        moves.push(best.to_string());
        moves.sort();
        let mut legal: Vec<String> = board.legal_moves().iter().map(|mv| mv.to_string()).collect();
        legal.sort();
        assert_eq!(moves, legal);
        // More lines than moves, and no moves at all.
        s.lines = 500;
        assert!(s.search(&board, &[], &limits).is_some());
        let mated: Position = "R5k1/5ppp/8/8/8/8/8/6K1 b - - 0 1".parse().unwrap();
        assert!(s.search(&mated, &[], &limits).is_none());
    }

    #[test]
    fn the_best_line_is_searched_first_at_the_next_depth() {
        // At some of these depths, a later line turns out better than the first.
        for fen in [
            "rnbqkb1r/pp2pppp/3p1n2/8/3NP3/2N5/PPP2PPP/R1BQKB1R b KQkq - 2 5",
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
        ] {
            let board: Position = fen.parse().unwrap();
            for depth in 1..=10 {
                let mut s = Searcher::new(1, Arc::default());
                s.lines = 3;
                let limits = Limits { depth: Some(depth), ..Default::default() };
                let (best, _) = s.search(&board, &[], &limits).unwrap();
                assert_eq!(s.tt.load(board.hash()).unwrap().mv, Some(best), "{fen}, depth {depth}");
            }
        }
    }

    #[test]
    fn detects_repetition() {
        let mut s = Searcher::new(1, Arc::default());
        let mut board = Position::default();
        for mv in ["g1f3", "g8f6", "f3g1", "f6g8"] {
            assert!(!s.is_repetition(&board));
            s.path.push(board.hash());
            board.play(mv.parse().unwrap());
        }
        assert!(s.is_repetition(&board));
        // A pawn move makes every earlier position unreachable.
        s.path.push(board.hash());
        board.play("e2e4".parse().unwrap());
        assert!(!s.is_repetition(&board));
    }

    #[test]
    fn lost_en_passant_is_not_a_repetition() {
        let mut s = Searcher::new(1, Arc::default());
        let mut board = Position::default();
        let mut play = |moves: &str| {
            for mv in moves.split(' ') {
                s.path.push(board.hash());
                board.play(mv.parse().unwrap());
            }
            s.is_repetition(&board)
        };
        // The same pieces come back, but e5xd6 is no longer possible.
        assert!(!play("e2e4 a7a6 e4e5 d7d5 g1f3 b8c6 f3g1 c6b8"));
        assert!(play("g1f3 b8c6 f3g1 c6b8"));
    }
}
