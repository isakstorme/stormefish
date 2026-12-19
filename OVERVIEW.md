# Code overview

What each file does, and which algorithms and techniques it uses. For setup and
everyday commands, see [README.md](README.md).

## How a move is made

1. `src/main.rs` reads UCI commands and keeps track of the position and the
   earlier positions of the game.
2. On `go`, it looks the position up in the opening book (`src/book.rs`). If the
   position is there, a book move is played at once.
3. Otherwise it starts a search (`src/search.rs`) on a separate thread.
4. The search looks ahead through possible moves and scores the resulting
   positions with `src/eval.rs`.
5. The best move is printed as `bestmove`.

Board representation, legal move generation and Zobrist hashing come from the
[cozy-chess](https://crates.io/crates/cozy-chess) library, which uses bitboards:
64-bit integers with one bit per square.

## Engine

### `src/search.rs`: search

The search is single-threaded.

**Core**

| Technique | What it does here |
| --- | --- |
| Iterative deepening | Searches to depth 1, 2, 3 and so on (at most 100), so a move is always ready when time runs out. |
| Principal variation search | Alpha-beta in negamax form. The first move gets the full window; the rest get a null window, and are searched again if they turn out better than expected. |
| Aspiration windows | From depth 5, starts with a window of ±25 centipawns around the previous score and widens it when the score falls outside. |
| Transposition table | Remembers the result and best move of positions already searched, keyed by Zobrist hash. New entries always replace old ones. The size is a power of two. |
| Quiescence search | At depth 0, continues with captures and queen promotions until the position is calm. When in check, it searches every move. |
| Mate scores | Counted by distance from the root, so shorter mates are preferred. Mate distance pruning skips lines that cannot beat a mate already found. |
| Draw detection | Repetition, the fifty-move rule and insufficient material. A single repetition already counts as a draw inside the search. |

**Looking deeper or shallower**

| Technique | Condition |
| --- | --- |
| Check extension | One ply deeper when in check. |
| Internal iterative reduction | One ply shallower at depth 5+ when the table has no move to try first. |
| Reverse futility pruning | Depth 6 or less: stop if the evaluation beats beta by 80 centipawns per ply. |
| Null move pruning | Depth 3+: if passing the turn still beats beta, stop. The reduction is 3 + depth/4. Not used when the side to move has only pawns and king, because of zugzwang. |
| Late move pruning | Depth 4 or less: skip quiet moves once more than 4 + 2·depth² have been tried. |
| Futility pruning | Depth 5 or less: skip quiet moves when the evaluation is at least 100 + 100·depth centipawns below alpha. |
| Late move reductions | Depth 3+: quiet moves from the fourth onwards are searched shallower, by an amount that grows with ln(depth)·ln(move number). |
| Delta pruning | Quiescence only: skip captures that cannot reach alpha even with a 200 centipawn margin. |
| SEE pruning | Quiescence only: skip captures that lose material. |

**Move ordering.** Alpha-beta cuts off more when good moves come first. The
order is:

1. The transposition table move
2. Captures that do not lose material and queen promotions, most valuable victim
   first and then least valuable attacker (MVV-LVA)
3. Two killer moves: quiet moves that recently caused a cutoff at the same ply
4. Other quiet moves by history score, which rises when a move causes a cutoff
   and falls when it was tried without success
5. Captures that lose material

Static exchange evaluation (SEE) decides whether a capture loses material. It
plays out all recaptures on the target square, least valuable piece first.

**Time management.** `Limits::budget` gives a soft limit (do not start another
iteration) and a hard limit (stop immediately). It plans for 30 more moves unless
told otherwise, adds three quarters of the increment, and normally never plans
more than a quarter of the clock for one move. It also sets aside time for lag
on every remaining move that the increment does not cover. When playing on a
clock, the search also stops early if there is only one legal move or it has
found a mate that deeper search cannot improve.

### `src/eval.rs`: evaluation

Scores a position in centipawns from the side to move's point of view.

- **Piece-square tables:** each piece has a value that depends on its square. The
  numbers are the published PeSTO values.
- **Tapered evaluation:** every piece has a middlegame and an endgame score,
  blended by how much material is left.
- **Bishop pair:** a bonus of 25 (middlegame) to 45 (endgame) centipawns.
- The tables are combined at compile time by a `const fn`.

There are no separate terms for king safety, pawn structure or mobility, and no
neural network. The file also holds the insufficient material check and the en
passant helper used elsewhere.

### `src/book.rs`: opening book

- Parses the book, which is compiled into the program with `include_str!`, into a
  hash map from position to moves.
- The key is the first four FEN fields. The en passant square is included only if
  the capture is legal, so the same position reached by different move orders
  matches.
- Picks by **weighted random choice**: a move played twice as often is picked
  twice as often.

### `src/main.rs`: UCI interface

- Reads commands from standard input: `uci`, `isready`, `ucinewgame`,
  `setoption`, `position`, `go`, `stop` and `quit`.
- The search runs on a **worker thread** and is interrupted through a shared
  atomic flag, so `stop` works while the engine is thinking.
- Options: `Hash` (table size in MB), `OwnBook` and `Move Overhead` (ms set aside
  for lag).
- The book is used only with a clock or a fixed time per move, not for analysis
  to a fixed depth or an infinite search.

### `src/lib.rs`

Exposes `book`, `eval` and `search` so the binaries and examples can share them.

## Tools

### `src/bin/bookgen.rs`: book builder

Reads a PGN file and counts how often the chosen player played each move in each
position. Only the player's own moves count. By default it covers the first 24
plies (12 moves per side) and leaves out moves played fewer than 3 times. Games
from other variants, custom starting positions and ultrabullet are skipped.
Results and engine evaluations are not considered.

### `examples/match.rs`: strength test

Plays two UCI engines against each other. Each opening is eight random plies, with
lopsided positions rejected, and is played twice with colours swapped for
fairness. Games run in parallel threads. It reports the score, the Elo difference
and a 95% confidence interval.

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

### `scripts/full_test.sh`: everything at once

Builds, runs `cargo test`, the puzzles (`examples/puzzles.rs`), a match against
the engine on `--base` (default `main`) and the gauntlet, then prints a summary
with each step's result and time. The base engine is built in a separate git
worktree in `target/base-tree`, and the match is skipped when `src/`, the book
and the Cargo files are unchanged from the base. A failed step is reported and
the others still run, except that nothing runs after a failed build.

### `scripts/update_book.sh`

Rebuilds the book from a PGN file, or downloads the games from Lichess first. It
writes to a temporary file, so a failed run does not damage the existing book.

### `scripts/setup.sh`

Prepares a fresh clone for Lichess: checks the required tools, builds the engine
and installs a fixed, tested version of lichess-bot. It does not need a token and
is safe to run again.

### `scripts/run_bot.sh`

Asks for and checks the Lichess token on the first run, builds the engine, copies
the configuration into `lichess-bot/` and starts the bot.

## Data and configuration

| File | Contents |
| --- | --- |
| `book/stormeman.book` | The generated opening book, one position per line with moves and game counts. Do not edit it by hand. |
| `lichess/config.yml` | Bot settings: engine options, accepted challenges, time controls and greetings. |
| `Cargo.toml` | Package details, the single dependency (cozy-chess) and release optimisations (link-time optimisation, one codegen unit). |
| `Cargo.lock` | Exact dependency versions. |
| `.gitignore` | Keeps build output, downloaded games, tokens and the `lichess-bot/` checkout out of git. |
| `README.md` | Setup and usage. |
| `CLAUDE.md` | Commands and rules for Claude Code. |
| `LICENSE` | MIT licence. |

Three things exist locally but are not in git: `lichess.token` (secret),
`data/` (downloaded games) and `lichess-bot/` (the bridge to Lichess).

## Tests

`cargo test --release` runs the unit tests, which sit at the bottom of each file:

- `search.rs`: finding mates, positions without legal moves, exchange evaluation,
  repetition and time budgets
- `eval.rs`: symmetry between colours and insufficient material
- `book.rs`: move picking, position keys, and that every move in the book is legal

The `tests/` folder holds tests that use the whole program:

- `uci.rs` starts the engine binary and talks UCI to it like lichess-bot does: the
  handshake and options, legal moves through a game, the book being used only
  when playing, mate in one, `stop` after `go infinite`, and the null move
  `0000` when there is no legal move
- `puzzles.rs` checks that every puzzle solution in `puzzles/lichess.csv` is legal

Strength is measured outside `cargo test`, because it takes minutes and the
result is a statistic rather than pass or fail: see `match.rs`, `gauntlet.sh`
and `full_test.sh` above.
