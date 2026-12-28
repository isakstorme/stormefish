//! Time management: how long to think about a move, given the limits of a
//! `go` command.

use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default)]
pub struct Limits {
    pub depth: Option<i32>,
    pub nodes: Option<u64>,
    pub movetime: Option<Duration>,
    /// Remaining clock time and increment for the side to move.
    pub clock: Option<(Duration, Duration)>,
    pub moves_to_go: Option<u32>,
    pub overhead: Duration,
    /// The engine also thinks in the opponent's time (the option `Ponder`), so that a part of
    /// the thinking is free.
    pub ponders: bool,
    /// Only when pondering: the moment the opponent played the expected move. There is no
    /// limit on the time until this is set. Each search has its own, so a late `ponderhit`
    /// can never reach the next one.
    pub ponderhit: Option<Arc<OnceLock<Instant>>>,
}

impl Limits {
    /// (soft, hard) limits: don't start a new iteration after `soft`, abort at `hard`.
    pub fn budget(&self) -> (Option<Duration>, Option<Duration>) {
        if let Some(t) = self.movetime {
            let t = t.saturating_sub(self.overhead).max(Duration::from_millis(1));
            return (Some(t), Some(t));
        }
        let Some((time, inc)) = self.clock else {
            return (None, None);
        };
        // Without a time control to reach, plan for fewer moves than a long game has: each
        // move gets a share of what is left. With 30, much of the clock was never used.
        let moves = self.moves_to_go.unwrap_or(22).clamp(1, 30);
        // Every future move costs overhead too, so set aside whatever the
        // increment will not pay back. Otherwise lag alone loses fast games.
        let slow_moves = self.moves_to_go.unwrap_or(30).clamp(1, 30);
        let reserve = self.overhead + self.overhead.saturating_sub(inc) * slow_moves;
        let time = time.saturating_sub(reserve).max(Duration::from_millis(1));
        let target = time / moves + inc * 3 / 4;
        // Never plan to spend more than a quarter of the clock on one move,
        // unless the time control is about to be reached.
        let cap = if moves <= 3 { time * 3 / 4 / moves } else { time / 4 };
        // The time spent pondering counts as thinking, so aim for more thinking when a part
        // of it is free. Half more leaves about as much on the clock as without pondering.
        let soft = if self.ponders { target * 9 / 10 } else { target * 3 / 5 };
        (soft.min(cap).into(), (target * 3).min(cap).into())
    }
}

/// When a search that pondered must stop. The time spent pondering counts as thinking, so
/// it stops when it would have without pondering, but not before `hit`. That is never later
/// than `hit + hard`, and only the time after `hit` is on our clock.
pub fn ponder_deadline(start: Instant, hit: Instant, hard: Duration) -> Instant {
    hit.max(start + hard)
}

/// How much of the soft limit to use on a clock.
///
/// `stable` is how many iterations in a row kept the best move. A new best move may well
/// be replaced again, so it is worth another iteration; one that has survived several is
/// probably right.
///
/// `effort` is the best move's share of the nodes, from 0 to 1. The other moves need few
/// nodes when they are clearly worse, as when taking back a queen. In positions from
/// the bot's games, a move with 95% at depth 9 to 13 was always still the best at depth
/// 17, and one with 50% in two of three cases. The usual share, 65%, changes nothing.
pub fn patience(stable: usize, effort: f64) -> f64 {
    const STABLE: [f64; 5] = [2.0, 1.5, 1.2, 1.0, 0.85];
    STABLE[stable.min(STABLE.len() - 1)] * (2.4 - 2.1 * effort)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_settled_move_gets_less_time() {
        assert!((0..10).all(|stable| patience(stable, 0.65) >= patience(stable + 1, 0.65)));
        assert!(patience(0, 0.65) > 1.0 && patience(100, 0.65) < 1.0);
        // A clear choice, and two moves that are about as good.
        assert!(patience(100, 0.97) < 0.4 && patience(100, 0.5) > 1.0);
    }

    #[test]
    fn pondering_counts_as_thinking() {
        let (start, second) = (Instant::now(), Duration::from_secs(1));
        // Hit after 1 of 3 seconds: 2 are left. After 10 seconds: none.
        assert_eq!(ponder_deadline(start, start + second, 3 * second), start + 3 * second);
        assert_eq!(ponder_deadline(start, start + 10 * second, 3 * second), start + 10 * second);
        // Hit at once: the whole limit, but no more.
        assert_eq!(ponder_deadline(start, start, 3 * second), start + 3 * second);
    }

    #[test]
    fn pondering_only_raises_the_soft_limit() {
        for (ms, inc) in [(300, 0), (6_000, 0), (60_000, 0), (117_000, 1_000), (5_000, 30_000)] {
            for moves_to_go in [None, Some(1), Some(2), Some(3), Some(20)] {
                let mut limits = Limits {
                    clock: Some((Duration::from_millis(ms), Duration::from_millis(inc))),
                    moves_to_go,
                    overhead: Duration::from_millis(10),
                    ..Default::default()
                };
                let (soft, hard) = limits.budget();
                limits.ponders = true;
                let (longer, same) = limits.budget();
                assert_eq!(same, hard);
                assert!(soft <= longer && longer <= hard, "{ms}+{inc}, {moves_to_go:?}");
                if (ms, moves_to_go) == (117_000, None) {
                    let ratio = longer.unwrap().as_secs_f64() / soft.unwrap().as_secs_f64();
                    assert!((ratio - 1.5).abs() < 1e-6);
                }
            }
        }
        // A fixed time for the move stays the same.
        let second = Duration::from_secs(1);
        let limits = Limits { movetime: Some(second), ponders: true, ..Default::default() };
        assert_eq!(limits.budget(), (Some(second), Some(second)));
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
    fn fifty_slow_moves_do_not_run_out_of_time() {
        // Every move takes the whole hard limit and all of the lag that was set aside.
        for (seconds, inc_ms) in [(5.0, 50), (60.0, 0), (60.0, 1000), (180.0, 0), (300.0, 2000)] {
            let overhead = Duration::from_millis(if seconds < 10.0 { 0 } else { 200 });
            let inc = Duration::from_millis(inc_ms);
            let mut left = Duration::from_secs_f64(seconds);
            for _ in 0..50 {
                let limits = Limits { clock: Some((left, inc)), overhead, ..Default::default() };
                let used = limits.budget().1.unwrap() + overhead;
                assert!(used < left, "{seconds}+{inc_ms}: {used:?} of {left:?}");
                left = left - used + inc;
            }
        }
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
