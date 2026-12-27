# Code overview

What each file does, and which algorithms and techniques it uses. For setup and
everyday commands, see [README.md](README.md).

## How a move is made

1. `src/uci.rs` reads UCI commands and keeps track of the position and the
   earlier positions of the game. `src/main.rs` only starts it.
2. On `go`, it looks the position up in the opening book (`src/book.rs`). If the
   position is there, a book move is played at once.
3. Otherwise it starts a search (`src/search.rs`) on a separate thread, with a
   time budget from `src/time.rs`.
4. The search looks ahead through possible moves and scores the resulting
   positions with a neural network (`src/network.rs`).
5. The best move is printed as `bestmove`.

The board (`src/position.rs`) and the legal move generator (`src/movegen.rs`) use
bitboards: 64-bit integers with one bit per square. The engine needs no other
libraries; [cozy-chess](https://crates.io/crates/cozy-chess) is only used to test
them.

## Engine

### `src/search.rs`: search

The search can use several threads (the `Threads` option; the bot uses 4). It
uses "lazy SMP": every thread searches the same position on its own, and they
help each other only through the shared transposition table, so a position one
thread has searched is cheap for the others. The main thread decides the move;
the helpers stop when it is done. In tests, 4 threads beat 1 thread by about
160 Elo at 100 ms per move.

**Core**

| Technique | What it does here |
| --- | --- |
| Iterative deepening | Searches to depth 1, 2, 3 and so on (at most 100), so a move is always ready when time runs out. |
| Principal variation search | Alpha-beta in negamax form. The first move gets the full window; the rest get a null window, and are searched again if they turn out better than expected. |
| Aspiration windows | From depth 5, starts with a window of ±25 centipawns around the previous score and widens it when the score falls outside. |
| Transposition table | Remembers the result and best move of positions already searched (`src/tt.rs`, below). |
| Quiescence search | At depth 0, continues with captures and queen promotions until the position is calm. When in check, it searches every move. |
| Mate scores | Counted by distance from the root, so shorter mates are preferred. Mate distance pruning skips lines that cannot beat a mate already found. |
| Draw detection | Repetition, the fifty-move rule and insufficient material. A single repetition already counts as a draw inside the search. |

**Looking deeper or shallower**

| Technique | Condition |
| --- | --- |
| Check extension | One ply deeper when in check. |
| Singular extension | Depth 8+, not in check: search the table move one ply deeper when it is much better than all others. To find out, the other moves are searched to about half the depth; the table move is singular if none comes within 80 centipawns of its table score. |
| Internal iterative reduction | One ply shallower at depth 5+ when the table has no move to try first. |
| Razoring | Depth 1 and 2: if the evaluation is 250 centipawns per ply or more below alpha, only search captures, and stop if they do not help. |
| Reverse futility pruning | Depth 6 or less: stop if the evaluation beats beta by 80 centipawns per ply, or 60 when improving. |
| Null move pruning | Depth 3+: if passing the turn still beats beta, stop. The reduction is 3 + depth/4. Not used when the side to move has only pawns and king, because of zugzwang. |
| Late move pruning | Depth 4 or less: skip quiet moves once more than 4 + 2·depth² have been tried, or half as many when not improving. |
| Futility pruning | Depth 5 or less: skip quiet moves when the evaluation is at least 100 + 100·depth centipawns below alpha. |
| Late move reductions | Depth 3+: quiet moves from the fourth onwards are searched shallower, by an amount that grows with ln(depth)·ln(move number), and by one ply more when not improving. |
| Delta pruning | Quiescence only: skip captures that cannot reach alpha even with a 200 centipawn margin. |
| SEE pruning | Depth 6 or less: skip moves that lose more than 60 centipawns per ply (quiet moves) or 100 (captures) by static exchange. In quiescence: skip every capture that loses material. |

A position is improving when the side to move is not in check and its evaluation
is higher than at its previous turn, two plies earlier. If it was in check then,
the turn before that counts; with nothing to compare with, it counts as improving.

**Move ordering.** Alpha-beta cuts off more when good moves come first. The
order is:

1. The transposition table move
2. Captures that do not lose material and queen promotions, most valuable victim
   first and then least valuable attacker (MVV-LVA)
3. Two killer moves: quiet moves that recently caused a cutoff at the same ply
4. Other quiet moves by history score, which rises when a move causes a cutoff
   and falls when it was tried without success. It is the sum of three scores: one
   for the move itself, and two ("continuation history") for the move as an answer
   to the opponent's last move and as a follow-up to our own move before that
5. Captures that lose material

Static exchange evaluation (SEE) decides whether a capture loses material. It
plays out all recaptures on the target square, least valuable piece first.

**Stopping.** The search checks the deadline from `src/time.rs` every 1,024
nodes. When playing on a clock, it also stops early if there is only one legal
move or it has found a mate that deeper search cannot improve, and thinks for a shorter or
longer time depending on how clear the best move is.

### `src/time.rs`: time management

`Limits` holds what a `go` command asked for: depth, nodes, time per move or the
clock. `Limits::budget` turns that into a soft limit (do not start another
iteration) and a hard limit (stop immediately). It plans for 30 more moves unless
told otherwise, adds three quarters of the increment, and normally never plans
more than a quarter of the clock for one move. It also sets aside time for lag
on every remaining move that the increment does not cover.

On a clock, `patience` then stretches or shortens the soft limit after each iteration, by
two signs of how clear the choice is:

- **Has the best move changed?** Twice the time right after a change, falling to 0.85 times
  after four iterations with the same move.
- **How much of the search went into it?** 1.35 times the time at a share of 50%, unchanged
  at about 65%, and 0.4 times at 95%, as when taking back a queen.

The hard limit does not change, so this cannot lose a game on time.

### `src/tt.rs`: transposition table

Remembers the result and best move of positions already searched, keyed by
Zobrist hash. New entries always replace old ones. The size is a power of two.
Shared by all threads without locks: each entry is packed into one 64-bit word
and stored next to the key XORed with that word, so an entry that two threads
wrote at once fails the key check.

### `src/network.rs`: evaluation

Scores a position in centipawns from the side to move's point of view, with a small
neural network (NNUE) in `src/network.bin`. It was trained on 36 million positions
from Stormefish's own games, to predict a mix of the search's score (70%) and the
result of the game (30%).

- **Inputs:** 768, one for each piece, colour and square.
- **Hidden layer:** 128 values, each the sum of the weights of the pieces on the
  board. They exist twice, as seen by White and by Black.
- **Output:** the hidden values are limited to 0 to 1 and squared (SCReLU), then
  multiplied by the output weights and added up.

All of it uses whole numbers. A move changes few pieces, so the hidden values are
not computed again: the evaluator remembers them for each ply, compares the pieces with
those of the parent position, and adds and subtracts the weights of what changed. On
processors with AVX2, found when the program runs, it uses a version of the same code
that handles 16 numbers at a time.

It beat the hand-written evaluation below by 322 Elo at 5+0.05, and is also faster.
Tests check that the scores are the same as those of a slow and simple calculation.

### `src/eval.rs`: the evaluation before the network

The search now only uses its piece values, for exchanges and move ordering, and the
insufficient material check. `examples/match.rs` still uses `evaluate`, to choose
balanced openings.

It scores a position in centipawns from the side to move's point of view. Every
term has a middlegame and an endgame value, blended by how much material is left
(**tapered evaluation**), so for example a passed pawn matters more as pieces
come off.

| Term | What it rewards or punishes |
| --- | --- |
| Material and piece-square tables | Each piece's value depends on its square. The numbers are the published PeSTO values, combined at compile time by a `const fn`. |
| Bishop pair | 25 (middlegame) to 45 (endgame) centipawns. |
| Passed pawns | A pawn with no enemy pawn ahead of it on its own or the adjacent files. The bonus grows with its rank, up to 60/120 on the seventh. Halved when the square in front is occupied. In the endgame it also counts how close each king is to the square in front: the enemy king far away is good, our own king close is good. |
| Isolated pawns | No friendly pawn on the adjacent files: −8/−12. |
| Doubled pawns | −8/−20 for each extra pawn on a file. |
| Mobility | For knights, bishops, rooks and queens: the number of squares they can move to that are not attacked by enemy pawns, compared with a typical number. |
| Rooks on open files | +30/+10 on a file with no pawns, +12/+8 on a file without own pawns. |
| King safety | Counts attacks by knights, bishops, rooks and queens on the squares around the enemy king, weighted by piece. Only counted with two or more attackers and our queen on the board, and only in the middlegame. A table turns the total into a bonus that grows faster than linearly, up to 500 centipawns. |
| King danger | Penalties for the king's own side: files without pawns on and next to the king's file while the enemy has a rook or queen, enemy pawns close in front of it (less when blocked by ours), squares next to it that are attacked but not defended or attacked twice, and squares from which an enemy piece can safely give check. |
| Tempo | +10/+5 for the side to move. |

The king danger weights were fitted to Stockfish's
evaluations of 223,000 quiet positions from Lichess games. Fitting to the results of
the games made them too large, and lost matches. The other values were chosen by hand
and checked with matches: the extra terms beat the plain tables by about 140 Elo at 100 ms per
move, while halving king safety or raising passed pawns or mobility by half
made no significant difference. A test checks that every puzzle position scores
the same with colours swapped.

**How the king danger weights were found.** They were fitted by a program, not by
hand:

1. *Positions:* 223,000 from the first 400 MB of the Lichess database for November
   2026, from games between players rated 1800 or more, without bullet games and
   losses on time. Every third position after the first 14 plies was used, if it was
   quiet (not in check, no capture or promotion just before or after) and the file
   had a Stockfish evaluation for it.
2. *Counts:* for each king, how often each danger occurs, White minus Black. Of 26
   candidates, 11 were kept.
3. *Fit:* the rest of the evaluation stayed fixed. The weights, a middlegame and an
   endgame value for each danger, were adjusted by gradient descent (Adam, 600
   steps) until the evaluation gave winning chances as close as possible to
   Stockfish's. Both scores are turned into chances with a logistic curve, and the
   error is the cross-entropy.
4. *Check:* a tenth of the games was kept out of the fit, and the error fell there
   too. The weights were then rounded, and very small ones set to zero.
5. *Matches:* several versions played `main`, and the best was kept. A better fit
   alone proves little: weights fitted to the results of human games lost matches.

The fitting program was an experiment and is not in the repository. `IDEAS.md` has
the plan for a proper one that tunes all weights.

The file also holds the insufficient material check.

### `src/book.rs`: opening book

- Parses the book, which is compiled into the program with `include_str!`, into a
  hash map from position to moves.
- The key is the first four FEN fields. The en passant square is included only if
  the capture is legal, so the same position reached by different move orders
  matches.
- Picks by **weighted random choice**: a move played twice as often is picked
  twice as often.

### `src/bench.rs`: benchmark

Searches 20 fixed positions (openings, middlegames and endgames) to a fixed depth
with one thread and a 16 MB table, cleared between positions, and prints the
total nodes and the speed. Nothing depends on time or chance, so the node count
is a fingerprint of the search. Changing the positions, depth or table size makes
it incomparable with earlier versions.

### `src/types.rs`, `bitboard.rs`, `attacks.rs`, `position.rs`, `movegen.rs`: board and move generation

- `types.rs`: colours, pieces, squares (a1 = 0 to h8 = 63) and moves, with their
  UCI text. Castling is the king's move, e1g1, where cozy-chess uses e1h1.
- `bitboard.rs`: a set of squares as a 64-bit number.
- `attacks.rs`: the squares each piece attacks. Bishops and rooks use magic
  bitboards; the ignored test `find_magics` found the numbers. The compiler
  computes all the tables.
- `position.rs`: the pieces as bitboards by type and by colour and as a list by
  square, plus the hash,
  checking pieces and pinned pieces, all updated by `play`. `null_move` passes
  the turn, for null move pruning. It reads and writes
  FEN. An en passant square is only kept when a legal capture exists, so
  positions that are equal under the repetition rule have the same hash.
- `movegen.rs`: legal moves only. Checks limit where pieces may go, pins keep
  them on a line, and the king avoids attacked squares, so no move has to be
  tried out first. `status` tells whether the game is won, drawn or still going.

### `src/san.rs`: move notation

Reads and writes moves like Nf3, for PGN files and the browser board.

### `src/perft.rs`: move generator test

Counts all positions a number of moves ahead. `stormefish perft <depth> [fen]`
prints the count after each first move, the total and the speed. The last move is
counted without being played.

### `examples/compare_movegen.rs`: speed against cozy-chess

Runs the same perft with both generators in turns and prints their speeds, with
the last move only counted and with it played too.

### `src/uci.rs`: UCI interface

- Reads commands from standard input: `uci`, `isready`, `ucinewgame`,
  `setoption`, `position`, `go`, `stop` and `quit`.
- The search runs on a **worker thread** and is interrupted through a shared
  atomic flag, so `stop` works while the engine is thinking.
- Options: `Hash` (table size in MB), `Threads`, `OwnBook` and `Move Overhead` (ms set aside
  for lag).
- The book is used only with a clock or a fixed time per move, not for analysis
  to a fixed depth or an infinite search.

### `src/lib.rs`

Exposes `book`, `eval`, `search`, `time` and `uci` so the binaries and examples
can share them. `src/main.rs` is the engine program: it calls `uci::run`, or
`bench::run` or `perft::run` when started as `stormefish bench` or `perft`.

## Tools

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
in [README.md](README.md) tells when to use which.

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
| `src/search.rs` | Finding mates (also with four threads), positions without legal moves, searching without an excluded move, singular moves, exchange evaluation, repetition, and the scores of continuation history |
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
