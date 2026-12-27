# Tools, tests and data

Everything around the engine: building the book, playing matches, making training data,
running the bot, and the tests. How the engine itself thinks is in
[OVERVIEW.md](../OVERVIEW.md), and the everyday commands are in [README.md](../README.md).

## Programs and scripts

### `src/bench.rs`: benchmark

Searches 20 fixed positions (openings, middlegames and endgames) to a fixed depth
with one thread and a 16 MB table, cleared between positions, and prints the
total nodes and the speed. Nothing depends on time or chance, so the node count
is a fingerprint of the search. Changing the positions, depth or table size makes
it incomparable with earlier versions.

### `src/perft.rs`: move generator test

Counts all positions a number of moves ahead. `stormefish perft <depth> [fen]`
prints the count after each first move, the total and the speed. The last move is
counted without being played.

### `examples/compare_movegen.rs`: speed against cozy-chess

Runs the same perft with both generators in turns and prints their speeds, with
the last move only counted and with it played too.

### `src/bin/bookgen.rs`: book builder

Reads a PGN file and counts how often the chosen player played each move in each
position. Only the player's own moves count. By default it covers the first 24
plies (12 moves per side) and leaves out moves played fewer than 3 times. Games
from other variants, custom starting positions and ultrabullet are skipped.
Results and engine evaluations are not considered.

### `examples/match.rs`: strength test

Plays two UCI engines against each other. Openings come from a file (`--openings`),
in random order, or are eight random plies, with lopsided positions rejected. Each is
played twice with colours swapped for fairness. The time is a clock with an increment or a fixed time per move; an engine
whose clock runs out loses, and those games are counted. Games run in parallel threads. It reports the score, the Elo difference
and a 95% confidence interval.

With `--sprt <elo0> <elo1>` it runs a sequential probability ratio test (SPRT)
of "A is elo0 Elo stronger" against "elo1 Elo stronger", at 5% risk of each
error, and stops when one is accepted. The log-likelihood ratio uses the
normalized GSPRT approximation that fishtest uses, with each pair of games on
one opening as a sample (pentanomial). It prints progress every 100 games on
stderr, and the verdict with the number of games it took.

### `examples/openings.rs`: openings for matches

Made `openings/lichess.txt` from the start of a month of the Lichess database: the
first 8 to 12 moves of each side in games between players rated 2200 or more,
without bullet and without duplicates, kept when Stockfish scores them within half a
pawn of equal.

### `examples/selfplay.rs`: training data

Stormefish plays fast games against itself, to train a neural network on. Each game
starts with part of an opening from `openings/lichess.txt` and four random moves,
and is skipped if one side is then more than 3 pawns ahead. Every move gets a fixed
number of nodes (5,000), so the games are the same on any computer, and one game
uses one thread. A game ends by the rules, when one side is 10 pawns ahead for 6
plies in a row, or as a draw when the score stays level for 12 plies late in the
game.

It saves the positions where the side to move is not in check and the best move is
not a capture or promotion, with the score of the search and the result of the
game: 32 bytes each. `check` looks for errors in a file and compares scores with
results, and `text` prints it in a format that the trainer
[bullet](https://github.com/jw1912/bullet) (MIT) reads.

### `examples/play.rs` and `examples/play.html`: play in the browser

`play.rs` is a small HTTP server built on the standard library, reachable only
from this computer. It keeps no game state: the page sends the full move list with
every request, and the server replays it. `play.html` is the board, in plain
HTML, CSS and JavaScript, with take back and PGN copy.

### `examples/puzzles.rs` and `scripts/sample_puzzles.py`: tactics test

`puzzles.rs` runs the engine on the Lichess puzzles in `puzzles/lichess.csv` and
reports how many it solves, by rating and by theme, with links to the missed
ones. A puzzle counts as solved when the engine finds every move of the
solution; a different mate also counts. `sample_puzzles.py` made that file: a
fixed sample of 1,000 puzzles from the Lichess puzzle database, spread evenly
over difficulty.

### `scripts/gauntlet.sh`: rating estimate

Runs `match.rs` against Stockfish at several `UCI_Elo` levels (default 2000,
2400 and 2800), prints a table with the score and performance rating at each
level, and the overall performance: the rating at which the expected score
against these opponents equals the actual score. With `--record` it appends the
table to `docs/strength.md`, with the date and commit, to follow strength over
time. Ratings are only comparable between runs with the same settings.

### `scripts/test_change.sh`: is a change better?

Builds the working tree and the engine on `--base` (default `main`), and plays
them against each other from `openings/lichess.txt` with `match.rs` and SPRT, by default `0 10` with a
`5+0.05` clock. `--quick` asks for 30 Elo at 50 ms per move, to find big gains fast. It stops when the result is clear and prints a summary for the commit
message. It refuses to run when `src/`, the book and the Cargo files are unchanged
from the base. Builds and logs go in `target/test-change/`, so the
`target/release` engine that a running bot uses is left alone.

### `scripts/cloud_test.sh`: the same on GitHub

Starts `.github/workflows/match.yml`, which builds both engines once and plays rounds
of 18 jobs (`match-round.yml`). Each job saves its result with `match.rs --save`;
`scripts/cloud_round.sh` adds up all results with `match.rs total`, and decides whether
to play another round. SPRT is only checked between rounds, so a match can play some
more games than needed. A pull request that changes the workflow plays 40 fast games of
the engine against itself, to check that it still works.

### `scripts/cloud_hours.sh`: how much was used

Adds up the running time of all matches on GitHub in one day, since the agents may use at
most 100 computer hours a day (see `CLAUDE.md`).

### `.github/workflows/test.yml`: tests on GitHub

Runs `cargo test` and the bench for every pull request, and for every push to `main` and
`main-candidate`. `main` only accepts a pull request that passed.

### `.github/workflows/rating.yml`: rating on the CCRL scale

Builds one version and plays it against the engines in `scripts/opponents.txt`, in three
jobs for each. `scripts/get_opponent.sh` downloads an engine and stops if its checksum is
wrong. `scripts/rating.py` finds the rating at which the expected score against all
opponents equals the real one, with a 95% interval for the luck in the games. A pull
request that changes these files plays 10 fast games against each engine.

### `scripts/update_book.sh`

Rebuilds the book from a PGN file, or downloads the games from Lichess first. It
writes to a temporary file, so a failed run does not damage the existing book.

### `scripts/build_pgo.sh`: profile-guided build

Builds the engine with profile-guided optimization, as described in the
[rustc book](https://doc.rust-lang.org/rustc/profile-guided-optimization.html). An engine
that counts how often each piece of code runs first searches the bench positions, and then
three others with four threads and a larger table. The compiler uses the counts to decide,
for example, what to inline and which code to keep together. The script fails if the bench
does not count the same nodes as in a normal build. Everything is built in `target/pgo/`.

Nothing uses it yet, because it was slower: a median of 5.7% in 32 pairs of bench runs
(Rust 1.99, Intel i5-8350U, 2026-12-27). In a simulation with cachegrind it ran 4% fewer
instructions, but guessed 33% more branches wrong. One reason is `pick` in
`src/search.rs`, which finds the best move left: a normal build does it almost without
branches, and the profile makes the compiler use them.

### `scripts/setup.sh`

Prepares a fresh clone for Lichess: checks the required tools, builds the engine
and installs a fixed, tested version of lichess-bot. It does not need a token and
is safe to run again.

### `scripts/run_bot.sh`

Asks for and checks the Lichess token on the first run, builds the engine, copies
the configuration into `lichess-bot/` and starts the bot. A bot that is already running
finishes its game first. While the bot runs, the computer does not go to sleep by itself.
`scripts/run_bot_matchmaking.sh` does the same, and also challenges other bots.

## Data and configuration

| File | Contents |
| --- | --- |
| `book/stormeman.book` | The generated opening book, one position per line with moves and game counts. Do not edit it by hand. |
| `openings/lichess.txt` | 4,000 realistic openings for test matches, as UCI moves. Made by `examples/openings.rs`. |
| `lichess/config.yml` | Bot settings: engine options, accepted challenges, time controls and greetings. |
| `Cargo.toml` | Package details, the single dependency (cozy-chess, only for tests) and release optimisations (link-time optimisation, one codegen unit). |
| `Cargo.lock` | Exact dependency versions. |
| `.gitignore` | Keeps build output, downloaded games, tokens and the `lichess-bot/` checkout out of git. |
| `README.md` | Setup and usage. |
| `OVERVIEW.md` | How the engine thinks. |
| `CLAUDE.md` | Commands and rules for Claude Code. |
| `.claude/agents/` | The roles of the agents that improve the engine: planner, coder and reviewer. |
| `.claude/settings.json` | Commands that Claude Code may not run, such as merging into `main`. |
| `docs/experiments.md` | Every change the agents tried, with a forecast and the result. |
| `docs/strength.md` | Measured ratings of each version. |
| `LICENSE` | MIT licence. |

Three things exist locally but are not in git: `lichess.token` (secret),
`data/` (downloaded games) and `lichess-bot/` (the bridge to Lichess).

## Tests

There are two kinds: tests of whether the code is correct, which pass or fail, and
matches that measure whether the engine is stronger. The table under "Which test to run"
in [README.md](../README.md) tells when to use which.

### Is the code correct?

`cargo test --release` runs all of these in about ten seconds. The unit tests sit at the
bottom of each file:

| File | What is checked |
| --- | --- |
| `src/types.rs` | Moves survive being written and read |
| `src/bitboard.rs` | Going through the squares of a set |
| `src/attacks.rs` | The magic bitboards give the same attacks as walking square by square, and the lines between squares |
| `src/position.rs` | Castling, en passant and promotion, equal hashes for equal positions, null moves, and refusing invalid FEN |
| `src/movegen.rs` | Legal moves in tricky positions, and whether a game is won or drawn |
| `src/san.rs` | Reading and writing moves like Nf3 |
| `src/search.rs` | Finding mates (also with four threads), positions without legal moves, exchange evaluation, repetition, and the scores of continuation history |
| `src/network.rs` | The score equals that of a slow and simple calculation, in every puzzle position and after every legal move from it. Some scores computed by a separate program. The weights are small enough for the short numbers used |
| `src/eval.rs` | The hand-written evaluation: symmetry between colours, dangers to a king, passed and doubled pawns, and insufficient material |
| `src/time.rs` | Never planning more time than is left, keeping some back for lag, and less time for a clear move |
| `src/tt.rs` | Packing of table entries |
| `src/book.rs` | Move picking, position keys, and that every move in the book is legal |
| `src/bench.rs` | The node count is the same twice in a row |
| `examples/match.rs` | Reading time controls and openings, and adding up the parts of a match |
| `examples/openings.rs` | Reading moves from a PGN |
| `examples/selfplay.rs` | A game can be repeated exactly, and a saved position is read back unchanged |

The `tests/` folder holds tests that use the whole program:

- `uci.rs` starts the engine binary and talks UCI to it like lichess-bot does: the
  handshake and options, legal moves through a game, the book being used only
  when playing, mate in one, `stop` after `go infinite`, `bench`, and the null move
  `0000` when there is no legal move
- `movegen.rs` checks our own move generator: the known perft counts of six
  positions, and over 100,000 positions from random games against cozy-chess,
  with the moves played compared in Nf3 notation too
- `puzzles.rs` checks that every puzzle solution in `puzzles/lichess.csv` is legal. It
  does not solve them

The trainer has its own tests: run `cargo test --release` in `training/trainer/`.

When a pull request changes the match or rating workflow, GitHub also plays a few fast
games, to check that the workflow still works.

### Is it stronger?

This takes minutes to hours, and the result is a statistic:

| Test | Opponent | Where |
| --- | --- | --- |
| `scripts/cloud_test.sh` | Another version, normally `main` | GitHub |
| `scripts/test_change.sh` | The same | This computer |
| `.github/workflows/rating.yml` | Five engines with a CCRL rating | GitHub |
| `scripts/gauntlet.sh` | Stockfish at limited strength | This computer |
| `examples/puzzles.rs` | None: counts solved puzzles, only a side check | This computer |
