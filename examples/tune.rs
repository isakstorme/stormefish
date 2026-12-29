//! Tunes the numbers in `src/params.rs` with games, by SPSA (simultaneous perturbation
//! stochastic approximation, J. C. Spall, 1992,
//! <https://www.chessprogramming.org/SPSA>).
//!
//!   tune start <pairs>                         prints a state with the values of this build
//!   tune play <state> <pairs> <engine> <time> <threads> <openings>    prints the changes
//!   tune add <state> <changes>...              prints the next state
//!   tune show <state>                          prints the values next to those of this build
//!
//! For each pair of games, every number is moved up or down by its step, at random. The engine
//! with these values plays the one with all of them moved the other way, once with each
//! colour. Then all numbers move a little towards the side that won. The games cannot tell
//! which number helped, but over thousands of pairs the useless changes cancel out.
//!
//! The steps get smaller with the pairs played, of `<pairs>` in total. A state can be played
//! on several computers at once, and their changes added up (see `scripts/cloud_tune.sh`).
//! The engine must be built with the feature `tune`, and this with the same network.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use stormefish::params;

// `match.rs` uses more of it.
#[allow(dead_code)]
mod games;
use games::{Pace, Uci, play, random, read_openings};

/// How the steps and the changes shrink: the values that Spall recommends.
const STEP_POWER: f64 = 0.101;
const CHANGE_POWER: f64 = 0.602;
/// This share of all pairs is added to the pairs played, so that the first changes are not
/// too large.
const HEAD_START: f64 = 0.1;
/// The step after the last pair, as a share of the range of a number.
const LAST_STEP: f64 = 0.05;
/// The change after the last pair, for each game won by more than the other side, as a share
/// of the step. In a simulation of 10,000 to 15,000 pairs with 20 numbers, half of this left
/// more to gain, and four times as much let luck move the numbers too far.
const LAST_CHANGE: f64 = 0.004;

#[derive(Clone, Debug, PartialEq)]
struct Number {
    name: String,
    value: f64,
    min: f64,
    max: f64,
}

/// The numbers, and how many pairs were played of how many.
#[derive(Clone, Debug, PartialEq)]
struct State {
    played: u64,
    total: u64,
    numbers: Vec<Number>,
}

impl State {
    /// The values of this build.
    fn new(total: u64) -> State {
        let numbers = params::all().into_iter().map(|(name, value, min, max)| Number {
            name: name.into(),
            value: value as f64,
            min: min as f64,
            max: max as f64,
        });
        State { played: 0, total, numbers: numbers.collect() }
    }

    fn parse(text: &str) -> Option<State> {
        let mut lines = text.lines();
        let (played, total) = lines.next()?.strip_prefix("pairs ")?.split_once(' ')?;
        let numbers = lines.map(|line| {
            let mut words = line.split(' ');
            let name = words.next()?.to_owned();
            let mut next = || words.next()?.parse().ok();
            Some(Number { name, value: next()?, min: next()?, max: next()? })
        });
        let state = State {
            played: played.parse().ok()?,
            total: total.parse().ok()?,
            numbers: numbers.collect::<Option<_>>()?,
        };
        (state.total > 0 && !state.numbers.is_empty()).then_some(state)
    }

    fn print(&self) -> String {
        let mut text = format!("pairs {} {}\n", self.played, self.total);
        for n in &self.numbers {
            text += &format!("{} {:.4} {} {}\n", n.name, n.value, n.min, n.max);
        }
        text
    }

    /// The step of each number when this many pairs were played, and the change for each
    /// game won by more, as a share of the step.
    fn sizes(&self, played: u64) -> (Vec<f64>, f64) {
        // Both are 1 after the last pair, and larger before.
        let total = self.total as f64;
        let played = (played as f64).min(total);
        let step = (total / played.max(1.0)).powf(STEP_POWER);
        let change = ((1.0 + HEAD_START) * total / (played + HEAD_START * total)).powf(CHANGE_POWER);
        let steps = self.numbers.iter().map(|n| (n.max - n.min) * LAST_STEP * step).collect();
        // The estimated slope is the result divided by the step, and `change` is what the
        // slope is multiplied with. As a share of the step, that is divided by it twice.
        (steps, LAST_CHANGE * change / (step * step))
    }
}

/// The changes of all numbers, from this many pairs.
#[derive(Debug, PartialEq)]
struct Changes {
    pairs: u64,
    changes: Vec<(String, f64)>,
}

impl Changes {
    fn parse(text: &str) -> Option<Changes> {
        let mut lines = text.lines();
        let pairs = lines.next()?.strip_prefix("changes ")?.parse().ok()?;
        let changes = lines.map(|line| {
            let (name, change) = line.split_once(' ')?;
            Some((name.to_owned(), change.parse().ok()?))
        });
        Some(Changes { pairs, changes: changes.collect::<Option<_>>()? })
    }

    fn print(&self) -> String {
        let mut text = format!("changes {}\n", self.pairs);
        for (name, change) in &self.changes {
            text += &format!("{name} {change:.6}\n");
        }
        text
    }
}

/// The state after these changes. All numbers stay within their limits.
fn add(state: &State, all: &[Changes]) -> Result<State, String> {
    let mut next = state.clone();
    for one in all {
        next.played += one.pairs;
        if one.changes.len() != next.numbers.len() {
            return Err("the changes are for other numbers".into());
        }
        for (n, (name, change)) in next.numbers.iter_mut().zip(&one.changes) {
            if n.name != *name {
                return Err(format!("changes of {name} instead of {}", n.name));
            }
            n.value += change;
        }
    }
    for n in &mut next.numbers {
        n.value = n.value.clamp(n.min, n.max);
    }
    Ok(next)
}

/// The values for both sides of a pair, when `up` tells which numbers the first one raises.
fn sides(state: &State, steps: &[f64], up: &[bool]) -> [Vec<i32>; 2] {
    [1.0, -1.0].map(|side| {
        let numbers = state.numbers.iter().zip(steps).zip(up);
        numbers
            .map(|((n, step), &up)| {
                let sign = if up { side } else { -side };
                (n.value + sign * step).clamp(n.min, n.max).round() as i32
            })
            .collect()
    })
}

/// Plays pairs of games and adds up the changes.
fn tune(state: &State, pairs: u64, engine: &str, pace: Pace, threads: usize, openings: &[Vec<String>]) -> Changes {
    let next = AtomicU64::new(0);
    let sum = Mutex::new(vec![0.0; state.numbers.len()]);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let mut engines = [Uci::start(engine, pace), Uci::start(engine, pace)];
                loop {
                    let pair = next.fetch_add(1, Ordering::Relaxed);
                    if pair >= pairs {
                        break;
                    }
                    let (steps, change) = state.sizes(state.played + pair);
                    let up: Vec<bool> = steps.iter().map(|_| random(2) == 1).collect();
                    for (engine, values) in engines.iter_mut().zip(sides(state, &steps, &up)) {
                        for (n, value) in state.numbers.iter().zip(values) {
                            engine.send(&format!("setoption name {} value {value}", n.name));
                        }
                    }
                    let opening = &openings[pair as usize % openings.len()];
                    let [a, b] = &mut engines;
                    let first = play(a, b, opening, pace);
                    let second = play(b, a, opening, pace);
                    // Games won by the first side minus games lost.
                    let won = |outcome: games::Outcome, color| match outcome.winner {
                        None => 0.0,
                        Some(winner) if winner == color => 1.0,
                        Some(_) => -1.0,
                    };
                    let result = won(first, stormefish::types::Color::White)
                        + won(second, stormefish::types::Color::Black);
                    let mut sum = sum.lock().unwrap();
                    for ((sum, step), up) in sum.iter_mut().zip(steps).zip(up) {
                        *sum += result * change * step * if up { 1.0 } else { -1.0 };
                    }
                }
            });
        }
    });
    let names = state.numbers.iter().map(|n| n.name.clone());
    Changes { pairs, changes: names.zip(sum.into_inner().unwrap()).collect() }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let usage = "usage: tune start <pairs> | play <state> <pairs> <engine> <time> <threads> <openings> | add <state> <changes>... | show <state>";
    let read = |file: &str| std::fs::read_to_string(file).unwrap_or_else(|e| panic!("cannot read {file}: {e}"));
    let state = |file: &str| State::parse(&read(file)).unwrap_or_else(|| panic!("{file} is not a state"));
    match args.as_slice() {
        ["start", total] => print!("{}", State::new(total.parse().expect(usage)).print()),
        ["play", file, pairs, engine, time, threads, openings] => {
            let openings = read_openings(&read(openings)).expect("openings");
            let pace = Pace::parse(time).expect(usage);
            let threads = threads.parse().expect(usage);
            print!("{}", tune(&state(file), pairs.parse().expect(usage), engine, pace, threads, &openings).print());
        }
        ["add", file, changes @ ..] if !changes.is_empty() => {
            let parse = |file: &&str| {
                Changes::parse(&read(file)).unwrap_or_else(|| panic!("{file} has no changes"))
            };
            let changes: Vec<Changes> = changes.iter().map(parse).collect();
            print!("{}", add(&state(file), &changes).unwrap().print());
        }
        ["show", file] => {
            let state = state(file);
            println!("After {} of {} pairs:", state.played, state.total);
            println!("| Number | Before | After | Limits |\n|---|---|---|---|");
            let before = State::new(state.total);
            for (old, new) in before.numbers.iter().zip(&state.numbers) {
                assert_eq!(old.name, new.name, "the state is of another version");
                println!("| {} | {} | {:.0} | {} to {} |", new.name, old.value, new.value, new.min, new.max);
            }
        }
        _ => panic!("{usage}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(value: f64) -> State {
        let number = |name: &str, max| Number { name: name.into(), value, min: 0.0, max };
        State { played: 0, total: 1000, numbers: vec![number("a", 100.0), number("b", 200.0)] }
    }

    #[test]
    fn files_can_be_read_again() {
        let mut state = State::new(500);
        state.played = 20;
        assert_eq!(State::parse(&state.print()), Some(state));
        let changes = Changes { pairs: 3, changes: vec![("a".into(), -0.5), ("b".into(), 2.0)] };
        assert_eq!(Changes::parse(&changes.print()), Some(changes));
        for text in ["", "pairs 0 10", "pairs 0 0\na 1 0 2", "pairs 0 10\na 1 0"] {
            assert_eq!(State::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn steps_shrink_to_their_last_size() {
        let state = state(50.0);
        let (steps, change) = state.sizes(1000);
        assert_eq!((steps, change), (vec![5.0, 10.0], LAST_CHANGE));
        let sizes: Vec<_> = [0, 1, 100, 500, 1000].map(|played| state.sizes(played).0[0]).into();
        assert!(sizes.windows(2).all(|pair| pair[0] >= pair[1]) && sizes[0] < 15.0, "{sizes:?}");
    }

    #[test]
    fn both_sides_move_in_opposite_directions_within_the_limits() {
        assert_eq!(sides(&state(50.0), &[5.0, 10.0], &[true, false]), [vec![55, 40], vec![45, 60]]);
        assert_eq!(sides(&state(98.0), &[5.0, 10.0], &[true, true]), [vec![100, 108], vec![93, 88]]);
    }

    #[test]
    fn changes_are_added_up() {
        let one = |a, b| Changes { pairs: 10, changes: vec![("a".into(), a), ("b".into(), b)] };
        let next = add(&state(50.0), &[one(1.5, -2.0), one(1.0, -100.0)]).unwrap();
        assert_eq!((next.played, next.numbers[0].value, next.numbers[1].value), (20, 52.5, 0.0));
        let other = Changes { pairs: 1, changes: vec![("a".into(), 1.0), ("c".into(), 1.0)] };
        assert!(add(&state(50.0), &[other]).is_err());
    }

    /// With made-up games, whose result depends on the distance to the best values, the
    /// numbers get close to them.
    #[test]
    fn finds_the_best_values() {
        let best = [30.0, 150.0];
        let mut state = State { total: 40_000, ..state(60.0) };
        let mut seed = 1u64;
        let mut random = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        for _ in 0..state.total {
            let (steps, change) = state.sizes(state.played);
            let up = [random() < 0.5, random() < 0.5];
            let loss = |values: &[i32]| -> f64 {
                let numbers = values.iter().zip(best).zip(&state.numbers);
                numbers.map(|((&v, best), n)| ((v as f64 - best) / (n.max - n.min)).powi(2)).sum()
            };
            let [a, b] = sides(&state, &steps, &up).map(|values| loss(&values));
            // Most games are drawn, and a small difference decides only a few.
            let result = if random() < 0.5 { 0.0 } else if random() < 0.5 + (b - a) * 2.0 { 1.0 } else { -1.0 };
            let changes = state.numbers.iter().zip(steps).zip(up).map(|((n, step), up)| {
                (n.name.clone(), result * change * step * if up { 1.0 } else { -1.0 })
            });
            let changes = Changes { pairs: 1, changes: changes.collect() };
            state = add(&state, &[changes]).unwrap();
        }
        for (n, best) in state.numbers.iter().zip(best) {
            assert!((n.value - best).abs() < 0.12 * n.max, "{state:?}");
        }
    }
}
