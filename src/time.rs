//! Time management: how long to think about a move, given the limits of a
//! `go` command.

use std::time::Duration;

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
    pub fn budget(&self) -> (Option<Duration>, Option<Duration>) {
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

/// How much of the soft limit to use on a clock, when the last `stable` iterations did
/// not change the best move. A new best move may well be replaced again, so it is worth
/// another iteration; one that has survived several is probably right.
pub fn patience(stable: usize) -> f64 {
    const PATIENCE: [f64; 5] = [2.0, 1.5, 1.2, 1.0, 0.85];
    PATIENCE[stable.min(PATIENCE.len() - 1)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_settled_move_gets_less_time() {
        assert!((0..10).all(|stable| patience(stable) >= patience(stable + 1)));
        assert!(patience(0) > 1.0 && patience(100) < 1.0);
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
