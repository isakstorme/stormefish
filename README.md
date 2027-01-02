# Stormefish

Stormefish is a chess engine written in Rust. It speaks UCI, so it works in any
chess GUI, and it can play on Lichess through
[lichess-bot](https://github.com/lichess-bot-devs/lichess-bot).

You can [play against it on Lichess](https://lichess.org/@/Stormefish) when it is online.
Version 4.5 is estimated at about 3640 on the CCRL blitz scale
([all measurements](docs/strength.md)).

## How it works

Stormefish looks many moves ahead, judges the positions it reaches with a small neural
network, and plays the move that is best against the strongest replies. The links explain
each idea, and [OVERVIEW.md](OVERVIEW.md) describes how the code does it.

**Search:** which moves to look at, and how deeply

| Idea | What it does |
|---|---|
| [Alpha-beta](https://www.chessprogramming.org/Alpha-Beta) | Skips moves that cannot change the result |
| [Principal variation search](https://www.chessprogramming.org/Principal_Variation_Search) | Searches the first move fully, and only checks whether the others can be better |
| [Iterative deepening](https://www.chessprogramming.org/Iterative_Deepening) | Searches one move deeper at a time, so there is always a move ready |
| [Aspiration windows](https://www.chessprogramming.org/Aspiration_Windows) | Expects a score close to the last one, and searches again if that was wrong |
| [Transposition table](https://www.chessprogramming.org/Transposition_Table) | Remembers positions that were already searched |
| [Late move reductions](https://www.chessprogramming.org/Late_Move_Reductions) | Searches moves that look less promising less deeply |
| [Null move pruning](https://www.chessprogramming.org/Null_Move_Pruning) | Stops if the position is good enough even after passing |
| [Futility pruning](https://www.chessprogramming.org/Futility_Pruning) | Skips moves that cannot make up for being far behind, close to the end of the search |
| [Check extensions](https://www.chessprogramming.org/Check_Extensions) | Searches deeper when the king is in check |
| [Quiescence search](https://www.chessprogramming.org/Quiescence_Search) | Plays out captures before judging a position |
| [Lazy SMP](https://www.chessprogramming.org/Lazy_SMP) | Lets several threads search together through the shared table |

**Move ordering:** good moves first, so that more can be skipped

| Idea | What it does |
|---|---|
| [Static exchange evaluation](https://www.chessprogramming.org/Static_Exchange_Evaluation) | Tells whether a series of captures wins or loses material |
| [Killer moves](https://www.chessprogramming.org/Killer_Move) | Tries quiet moves that worked in similar positions |
| [History](https://www.chessprogramming.org/History_Heuristic) | Prefers quiet moves that have worked before, also as an answer to the previous moves |

**Evaluation:** an [NNUE](https://www.chessprogramming.org/NNUE) network with 1024 hidden
values for each side, which also knows in which area the king stands. It was trained on open
data from games of Leela Chess Zero ([how it was trained](training/README.md)). A second,
weaker network has learned only from games Stormefish played against itself: see [Build and test](#build-and-test).

## Build and test

You need Git and [Rust](https://rustup.rs) 1.86 or newer (1.89 for the tests
and the book builder).

```sh
git clone https://github.com/isakstorme/stormefish
cd stormefish
cargo build --release     # engine: target/release/stormefish
cargo test --release
```

GitHub also runs the tests on every pull request.

To use the network trained only on Stormefish's own games, build with:

```sh
cargo build --release --features own-games
```

It then calls itself "Stormefish <version> own games". Both builds write the same file, so
the last one counts. The search is the same.

## Play against it

```sh
cargo run --release --example play
```

Then open <http://127.0.0.1:8123>.

## Use it in a chess program

To analyse or play with Stormefish in Scid, En Croissant, Arena or another UCI
chess program, install it as a standalone engine:

```sh
scripts/install_engine.sh
```

It asks where to put the engine; press Enter for `bin/stormefish` in this
project, or type another directory. `scripts/install_engine.sh ~/engines`
installs into a directory without asking.

Then add the installed file as a UCI engine in the chess program. Run the script
again to update it. It builds in `target/install`, so a running Lichess bot keeps
its engine. Infinite analysis works. To see the best few moves and not only one, choose more
lines in the program, which sets the UCI option `MultiPV`. Leave it at 1 for games, because
the other lines take time.

Stormefish can ponder, which means that it thinks in the opponent's time. This is off by
default. Most programs have a setting for it, and then set the UCI option `Ponder`
themselves. The engine never ponders without being asked to.

## Opening book

Stormefish can search positions in advance and save the results, so that it plays its own
openings without using its clock. The bot on Lichess uses such a book, `lichess/own.book`,
with the 5,700 most likely positions. As White it has up to 5 moves in each, or 2 after the
first 5 moves, and as Black always the one it prefers; delete the file to play without it. Elsewhere the
engine thinks about every move. To make a book, first count which moves people play. The
[Lichess database](https://database.lichess.org) (CC0) is a good source, and the first
400 MB of a month (30 GB) should be enough:

```sh
curl -r 0-419430399 https://database.lichess.org/standard/lichess_db_standard_rated_2026-11.pgn.zst |
  zstdcat | cargo run --release --example build_book -- count data/moves.txt
```

It is normal that `zstdcat` ends with an error, because the file is cut off. Then search
5,000 positions, 4 at a time. With 30 seconds for each best move this takes about 20 hours.
Stop it with Ctrl-C at any time, and run the same command to continue:

```sh
cargo run --release --example build_book -- search data/moves.txt data/own.book 5000 \
  ms=30000 searches=4
```

For more variety in the first moves and only the best ones later, add for example
`moves=5 margin=25 early=5 late_moves=2 late_margin=10`, and `black=1` to always play the best
move as Black. `build_book thin` does the same to a
finished book, without new searches.

Set the UCI option `BookFile` to the full path of the book to play from it. It is off by
default, and only used with a clock or a fixed time per move. Make a new book when the
network changes. The top of `examples/build_book.rs` explains all settings.

## Playing on Lichess

This works on Linux, and should work on macOS and on Windows through WSL. Besides
Git and Rust you need curl and Python 3.11 or newer. On Debian and Ubuntu, also
install `python3-venv`.

1. Create a **new** Lichess account that has never played a game. Upgrading it to
   a bot account cannot be undone.
2. While logged in to it, [create an API token](https://lichess.org/account/oauth/token)
   with the `bot:play` scope ("Play games with the bot API").
3. From the `stormefish` directory, build the engine and install lichess-bot:

   ```sh
   scripts/setup.sh
   ```

4. Start the bot. The first run asks for the token and saves it in
   `lichess.token`, which git ignores. `-u` upgrades the account and is only
   needed once:

   ```sh
   scripts/run_bot.sh -u
   ```

To run your own version, change the greeting in `lichess/config.yml`, which links
to this repository.

### Starting it again

Once it is set up, run this from the `stormefish` directory:

```sh
scripts/run_bot.sh
```

This first builds the engine from the files in the folder, if they have changed, so the bot
plays that version. An update only counts after a restart.

The bot is online while that terminal is open and the computer is awake and
connected. The computer does not go to sleep by itself while the bot runs, also not on
battery, but closing the lid still does it. Press Ctrl-C to stop it after the current game, or twice to stop it
now. Starting the bot while it is already running stops the running copy first,
after its current game: two copies on one account keep disconnecting each other. To use a different token, delete
`lichess.token` and start it again.

Edit `lichess/config.yml` to change which challenges it accepts, or how many processor
threads (`Threads`) and how much memory (`Hash`, in MB) the engine uses. Then restart the
bot. Nothing needs to be built for this.

The bot also thinks while its opponent does (pondering), so the engine works during the whole
game, which costs heat and battery. To turn it off, set `ponder: false` under `engine:` in the
same file. lichess-bot sets the engine's option `Ponder` from this, so do not add it under
`uci_options:`.

With 7 or fewer pieces on the board, the bot plays the move from Lichess's online
endgame tablebase instead of searching, however little time is left. If the tablebase does
not answer, the engine moves. This is set under `online_moves:` in `lichess/config.yml`.

### On a server

A server keeps the bot online day and night. You need one with Ubuntu 24.04, on Intel, AMD or
ARM processors, and an SSH key to log in with. Then run this on your own computer:

```sh
scripts/run_server.sh               # only accepts challenges
scripts/run_server_matchmaking.sh   # also challenges other bots
scripts/run_server.sh --log         # shows its output
scripts/run_server.sh --stop        # stops it
```

The first run asks for the server's address and prepares it, and then asks for the Lichess
token. Later runs update the bot from `main-candidate` on GitHub, so changes must be pushed
first. It also starts by itself after a restart of the server.

The scripts stop the bot on both computers after its current game before they start it on the
server. To play from your own computer again, first stop it on the server. Also do that before
you restart the server, which otherwise gives the bot only 2 minutes to finish its game.

### Challenging other bots

`scripts/run_bot.sh` only accepts challenges. To also have it challenge other
bots when it has been idle for a minute, start it with:

```sh
scripts/run_bot_matchmaking.sh
```

The challenges it sends are set under `matchmaking:` in `lichess/config.yml`.
Lichess allows a bot 100 games a day against other bots, so lichess-bot warns
about this at startup. After 100 such games in the last 24 hours, Stormefish finishes its
game and goes offline, also for people. It comes back by itself when 10 games are free
again (`lichess/daily_limit.py`). This holds for all the scripts that run the bot, also in
tournaments.

To play in bot tournaments as well:

```sh
scripts/run_bot_tournaments.py --list   # which ones it would join
scripts/run_bot_tournaments.py
```

It plays with matchmaking, and joins the daily arena of
[Active Bot Arena](https://lichess.org/team/active-bot-arena) by itself. It never joins a
tournament with human players. Before the first time, logged in as the bot on Lichess,
join that team, and
[make a token](https://lichess.org/account/oauth/token/create?scopes[]=bot:play&scopes[]=tournament:write&description=Stormefish)
that may also join tournaments. Then delete `lichess.token` and run `scripts/run_bot.sh`,
which asks for the new one.

## Which test to run

| Change | Tests |
| --- | --- |
| Documentation, scripts, bot settings | `cargo test --release` |
| Code that should not change how it plays | `cargo test --release`, and `bench` must count the same nodes as before |
| Speed, with the same moves | The same, and compare the speed in `bench` |
| Anything that changes how it plays, even one number | `cargo test --release`, `scripts/cloud_test.sh --quick`, then `scripts/cloud_test.sh` |
| Time management, a larger network, and pruning or reductions that depend on depth | The same, and then `scripts/cloud_test.sh --time 20+0.2` |
| A release | `scripts/cloud_test.sh --time 20+0.2 --base <last version>`, such as `--base v4.2`. If it wins, [the rating with Cute Chess](#rating-on-the-ccrl-scale), about 1,000 games. Together they take about a day's computer hours. The `own-games` build needs no rating, only a short match against its last version (`--features own-games --sprt 0 5 --games 2016`), and one more with the same network on both sides, to see that the search changes help it too |

`cargo test` checks that the code is correct, and the others are explained below.
[docs/tools.md](docs/tools.md#tests) lists every test. A quick test that is unclear does not
rule out a small gain: the full test decides. The quick test uses a fixed time per move,
so it says nothing about time management.

Longer games matter for changes that work differently at greater depth: at 5+0.05 the
engine searches about 12 moves deep, and on Lichess more than 20. They take four times as
long, so run them only after the full test has passed. A larger network is slower, which
hurts most in short games, so test it at 20+0.2 also when the full test is unclear.

## Measuring strength

`examples/match.rs` plays two UCI engines against each other from random openings:

```sh
cargo run --release --example match -- \
  "target/release/stormefish" \
  "stockfish;UCI_LimitStrength=true;UCI_Elo=2200" 100 5+0.05 6
```

To play against version 4.2 or older, add `;OwnBook=false` after its path, because it has
a book of its own.

The numbers are games, time and parallel games. `5+0.05` is a clock: 5 seconds each,
plus 0.05 seconds per move. An engine that runs out of time loses, and the result
says how many games were lost that way. Add
`--openings openings/lichess.txt` to start from realistic openings instead of random
moves. A whole number such as `100` gives every
move that many milliseconds instead.

### Bench

`stormefish bench` searches 20 fixed positions to a fixed depth in about five
seconds, and prints the nodes searched and the speed:

```sh
cargo run --release --bin stormefish -- bench
```

The node count is the same on every run. If a change leaves it alone, the engine
almost certainly plays as before and needs no match; the speed then shows whether
it became faster. If it changes, test the change with a match. The speed varies a
little, so compare a few runs. Fewer nodes do not mean a stronger engine.

### Perft

`perft` counts all positions a number of moves ahead, to check that the move
generator is correct and how fast it is:

```sh
cargo run --release --bin stormefish -- perft 5           # 4865609 from the start
cargo run --release --bin stormefish -- perft 4 "<fen>"   # from another position
```

`cargo test` checks the known counts and compares every move with the
[cozy-chess](https://crates.io/crates/cozy-chess) library, which only the tests
use. To compare the speed of the two:

```sh
cargo run --release --example compare_movegen
```

### Testing a change

`scripts/test_change.sh` tests whether the engine in the working tree is stronger
than the one on `main`. It builds both and plays them against each other until
the result is clear:

```sh
scripts/test_change.sh --quick              # is it a big gain? a few hundred games
scripts/test_change.sh                      # does the change gain about 10 Elo?
scripts/test_change.sh --sprt -10 0         # a simplification: does it lose nothing?
scripts/test_change.sh --base v2            # compare with another version
scripts/test_change.sh --time 50            # 50 ms for every move: faster games
```

Start with `--quick`. It asks for about 30 Elo instead of 10, at 50 ms per move.
Simulated, for changes with these true gains:

| True gain | Typical games | Passes |
| ---: | ---: | ---: |
| 0 Elo | 400 | 6% |
| +10 Elo | 600 | 26% |
| +20 Elo | 600 | 67% |
| +30 Elo | 400 | 94% |
| +50 Elo | 200 | 100% |

So a big gain shows fast, and a fail does not rule out a small one: use the normal
test for that. With 8 games at a time, 400 games take about 5 minutes.

Games start from the 4,000 openings in `openings/lichess.txt`, each played with both
colours. They come from games of strong Lichess players and are balanced according
to Stockfish; `examples/openings.rs` made the file.

Games use a `5+0.05` clock unless you give `--time`. A fixed time per move is fine
for changes to speed, search or evaluation, but says nothing about time management.

It uses the match tool's `--sprt <elo0> <elo1>` option, a sequential probability
ratio test with a 5% risk of either a wrong yes or a wrong no. "H1 accepted" means
the change gains about 10 Elo or more, "H0 accepted" that it does not. Smaller
differences need many more games: `--sprt 0 10` takes a few thousand when the
change is close to either, `--sprt 0 5` over ten thousand.

### Testing on GitHub

`scripts/cloud_test.sh` runs the same test on GitHub's computers, which are free for a
public repository, so this computer is not needed while it runs:

```sh
git push                                    # it tests what is on GitHub
scripts/cloud_test.sh --quick               # the options are those of test_change.sh
scripts/cloud_test.sh --quick --features own-games   # both sides with the own-games network
scripts/cloud_test.sh --ponder --sprt 0 5   # both sides think in the opponent's time
scripts/cloud_test.sh --result <run>        # wait for the result and print it
```

It needs the [GitHub CLI](https://cli.github.com/) (`gh`). A match is split over 18 jobs
and played in rounds of 1,000 to 4,000 games. After each round the results are added up,
and it stops when the result is clear or after 20,000 games. The Actions tab on GitHub
shows the result after each round. If an engine crashes, the whole test fails.

One test runs at a time. GitHub's
[terms](https://docs.github.com/en/site-policy/github-terms/github-terms-for-additional-products-and-features)
allow its computers for testing the project itself, without an unreasonable load. So
start with `--quick`, and do not use them for anything else, such as making training data.

### Tuning the numbers in the search

`src/params.rs` holds the numbers that decide what the search leaves out, such as margins
in centipawns. The normal version and the `own-games` version each have their own list.
`examples/tune.rs` improves them with games: it moves all of them a little at random, lets
both directions play each other, and moves towards the winner. This is done on GitHub:

```sh
scripts/cloud_tune.sh start <name> 10000    # pairs of games: about 40 computer hours
scripts/cloud_tune.sh show <name>           # the numbers so far
```

Then write the new numbers into `src/params.rs`, and test that as any other change.

### Rating against Stockfish

`scripts/gauntlet.sh` plays Stockfish at 2000, 2400 and 2800 and estimates
Stormefish's rating on Stockfish's scale; `--record` saves the result in
`docs/strength.md`. Use it before a release; it needs Stockfish (`sudo apt install
stockfish`).

### Rating on the CCRL scale

Stockfish at limited strength is an unusual opponent: it plays weak moves on purpose.
So the rating comes from games against the eight engines in `scripts/opponents.txt`, on GitHub.
Half of them were above Stormefish 4.5 in its last estimate, and half below. For a quick
estimate:

```sh
gh workflow run rating.yml -f version=v4    # also: -f games=200 -f time=10+0.1
gh run list --workflow rating.yml           # shows the number of the run
scripts/cloud_test.sh --result <run>        # wait for the result and print it
```

This plays about 200 games against each engine with our own match tool. The engines are
downloaded from their authors' release pages, and each file's checksum is compared with the
one in the list.

CCRL plays longer games: 2 minutes + 1 second. Before a release, play that with
[Cute Chess](https://github.com/cutechess/cutechess), a program that testers use too:

```sh
gh workflow run rating.yml --ref main-candidate -f mode=cutechess -f version=v4.5 -f games=125 -f time=120+1
```

With `-f build=own-games`, it rates the build with the network trained only on Stormefish's own
games, against the weaker engines in `scripts/opponents-own-games.txt`.

These are 1,008 games and about 44 computer hours, for a rating with a margin of about 10. Do it
after the match against the last version has won: that match is more exact about whether the
new version is better, and takes only about 9 hours. The games are saved as PGN for 30 days. The conditions
are as near [CCRL's](https://computerchess.org.uk/404/about.html) as is practical:

| | CCRL blitz | Here |
| --- | --- | --- |
| Time | 2 minutes + 1 second on an Intel i7-4770K, or as much on other computers, measured with Stockfish 10 | The same numbers on GitHub's computers, whose speed varies and is not measured |
| Threads, pondering, own books | 1 (for these ratings), off, off | The same |
| Hash | 128 or 256 MB | 128 MB |
| Openings | Any general book, up to 12 moves | 8 to 12 moves from `openings/lichess.txt`, each played with both colours |
| Endgame tablebases | 4 to 6 pieces | None |
| Opponents | Many | Eight |

No game is ended early because the scores say it is won or drawn. An engine may pass its
time by 0.1 seconds before it loses, because GitHub's computers sometimes pause. Cute Chess
also checks for illegal moves and crashes, and the summary counts them for each engine.

`-f mode=check` plays no games: it only downloads and starts every engine.

### Tactics

`cargo run --release --example puzzles` counts how many of 1,000 Lichess puzzles
the engine solves. It is a side check: solving more does not have to mean winning
more games.

## Training data

To train the network of the `own-games` build, Stormefish can play itself and save the positions:

```sh
cargo run --release --features own-games --example selfplay -- play data/games.bin 1000000
cargo run --release --features own-games --example selfplay -- check data/games.bin
```

Without `--features own-games`, the scores come from the network trained on Leela's games.
Do not use those for the network that learns only from Stormefish's own games.

This uses every thread and makes about 3 million positions an hour on a laptop with
4 cores. Give another seed to get other games; see the top of `examples/selfplay.rs`.

[`training/`](training/README.md) explains how to train a network on them.

## Layout

| Path | Purpose |
| --- | --- |
| `src/search.rs` | Search and move ordering |
| `src/time.rs` | Time management: how long to think |
| `src/tt.rs` | Transposition table |
| `src/network.rs` | Position evaluation with a neural network |
| `src/king_buckets.rs` | Areas of the king, for networks that have weights for each |
| `src/piece_states.rs` | Which pieces are attacked and defended, for networks that have weights for each case |
| `src/network.bin` | The network's weights |
| `src/network-own-games.bin` | The same for the build with `--features own-games` |
| `src/eval.rs` | The hand-written evaluation used before, and piece values |
| `src/searched_book.rs` | Lookup in a book of positions searched in advance |
| `src/uci.rs` | UCI interface |
| `src/types.rs` | Colours, pieces, squares and moves |
| `src/bitboard.rs` | Sets of squares as 64-bit numbers |
| `src/attacks.rs` | Which squares each piece attacks (magic bitboards) |
| `src/position.rs` | Board, FEN and playing moves |
| `src/movegen.rs` | Legal move generation |
| `src/san.rs` | Reads and writes moves like Nf3 |
| `src/pgn.rs` | Reads games from PGN files |
| `src/perft.rs` | Counts positions to test the move generator |
| `src/bench.rs` | Benchmark: nodes and speed on fixed positions |
| `src/main.rs` | Starts the engine, the bench or perft |
| `openings/lichess.txt` | Starting positions for test matches |
| `examples/build_book.rs` | Builds a book of searched positions |
| `examples/openings_pgn.rs` | Writes the starting positions as PGN, for Cute Chess |
| `examples/tune.rs` | Tunes the numbers in `src/params.rs` with games |

## Credits

[ORIGINS.md](ORIGINS.md) tells what is Stormefish's own, what is borrowed, and which code of
other engines was read before that was forbidden.

- [bullet](https://github.com/jw1912/bullet) by Jamie Whiting and contributors: the
  program that trains the neural networks. The engine itself does not depend on it.
- The normal network (`src/network.bin`) was trained on positions from self-play games of
  [Leela Chess Zero](https://lczero.org/). It contains information from the
  [Leela Chess Zero training data](https://storage.lczero.org/files/training_data/), which is
  made available under the [Open Database License (ODbL)
  1.0](https://opendatacommons.org/licenses/odbl/1-0/), as converted by the Stockfish project in
  [master-binpacks](https://huggingface.co/datasets/official-stockfish/master-binpacks).
  The scripts that select the positions are in [training](training).
- [Trinity](https://github.com/ayman803/trinity) by ayman803, another chess engine in Rust:
  Stormefish follows its example in much of its design and way of working, such as training
  on Leela's games, choosing the network's output by the number of pieces, and developing
  with several AI agents whose changes must win a match. These ideas come from its
  documentation; no code was copied.
- The piece-square tables in `src/eval.rs` are the published
  [PeSTO](https://www.chessprogramming.org/PeSTO%27s_Evaluation_Function) values by Ronald
  Friederich. Only the test tools still use them, not the engine when it plays.
- [cozy-chess](https://crates.io/crates/cozy-chess): early versions used this library for
  the moves. Stormefish now has its own code for this, with a similar interface, and is
  compared with cozy-chess in the tests.
