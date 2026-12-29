//! The numbers in the search that are tuned with games (`examples/tune.rs`).
//!
//! The normal build and the one with `own-games` each have values of their own, since they
//! fit the scores of one network. Without the feature `tune` they are constants, so they
//! cost no time. With it, each is also a UCI option.

macro_rules! params {
    ($($(#[$doc:meta])* $name:ident: $normal:literal, $own_games:literal, $min:literal..=$max:literal;)*) => {
        $(
            $(#[$doc])*
            #[cfg(not(feature = "tune"))]
            #[inline(always)]
            pub const fn $name() -> i32 {
                if cfg!(feature = "own-games") { $own_games } else { $normal }
            }

            $(#[$doc])*
            #[cfg(feature = "tune")]
            #[inline(always)]
            pub fn $name() -> i32 {
                values::$name.load(std::sync::atomic::Ordering::Relaxed)
            }
        )*

        #[cfg(feature = "tune")]
        #[allow(non_upper_case_globals)]
        mod values {
            use std::sync::atomic::AtomicI32;
            $(pub static $name: AtomicI32 =
                AtomicI32::new(if cfg!(feature = "own-games") { $own_games } else { $normal });)*
        }

        /// The name, value, smallest and largest value of each.
        pub fn all() -> Vec<(&'static str, i32, i32, i32)> {
            vec![$((stringify!($name), $name(), $min, $max)),*]
        }

        /// Changes one of them. False if there is none with this name.
        #[cfg(feature = "tune")]
        pub fn set(name: &str, value: i32) -> bool {
            match name {
                $(stringify!($name) => values::$name.store(
                    value.clamp($min, $max), std::sync::atomic::Ordering::Relaxed),)*
                _ => return false,
            }
            true
        }
    };
}

// Name: value in the normal build, value with own-games, and the limits for the tuning.
// Scores are in centipawns. Names ending in `_100` are in hundredths.
params! {
    /// Razoring, for each ply of depth.
    razoring: 250, 250, 50..=700;
    /// Reverse futility pruning, for each ply of depth.
    reverse_futility: 80, 80, 20..=200;
    /// The same when the position is improving.
    reverse_futility_improving: 60, 60, 10..=200;
    /// Reduction of the null move search, and what each ply of depth adds.
    null_move_100: 300, 300, 100..=600;
    null_move_depth_100: 25, 25, 0..=60;
    /// Futility pruning, and what each ply of depth adds.
    futility: 100, 100, 0..=400;
    futility_depth: 100, 100, 20..=300;
    /// Late move pruning: the number of quiet moves, and what depth squared adds.
    late_moves_100: 400, 400, 0..=1200;
    late_moves_depth_100: 200, 200, 50..=600;
    /// Material that a quiet move or a capture may lose, for each ply of depth.
    quiet_loss: 60, 60, 10..=200;
    capture_loss: 100, 100, 20..=300;
    /// Futility pruning of captures in quiescence search.
    quiescence_futility: 200, 200, 50..=500;
    /// How far the other moves must score below a singular move.
    singular: 80, 80, 10..=200;
    /// The first aspiration window.
    window: 25, 25, 8..=100;
    /// Late move reductions: base + ln(depth) * ln(move number) / divisor.
    reduction_100: 50, 50, -50..=200;
    reduction_divisor_100: 200, 200, 100..=400;
    /// History bonus for a cutoff, for depth squared, and its limit.
    history: 16, 16, 4..=64;
    history_limit: 1200, 1200, 300..=4000;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_within_their_limits() {
        for (name, value, min, max) in all() {
            assert!(min < value && value < max, "{name}");
        }
    }

    // `set` is not tested here: the values are shared with the tests that run at the same time.
}
