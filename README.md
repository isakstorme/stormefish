# Stormefish

Stormefish is a chess engine written in Rust. It speaks UCI, so it works in any
chess GUI, and it can play on Lichess through
[lichess-bot](https://github.com/lichess-bot-devs/lichess-bot).

## Build and test

You need Git and [Rust](https://rustup.rs) 1.85 or newer.

```sh
git clone https://github.com/isakstorme/stormefish
cd stormefish
cargo build --release     # engine: target/release/stormefish
cargo test --release
```

## Play against it

```sh
cargo run --release --example play
```

Then open <http://127.0.0.1:8123>.

## Run it in a web browser

Stormefish also compiles to WebAssembly, so a web page can run it without a
server:

```sh
scripts/build_wasm.sh                 # target/wasm/stormefish.wasm and stormefish-worker.js
scripts/build_wasm.sh ../site/play    # also copies both files there
```

The page talks to `stormefish-worker.js`, a Web Worker that runs the engine
off the main thread. It answers the same questions as `examples/play.rs`: the
position with its legal moves, and the engine's move. The browser version
searches with one thread. See `wasm/src/lib.rs` for the interface.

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
its engine. Infinite analysis works; the opening book is only used in timed
games.

## Opening book

Stormefish plays the openings of the Lichess player
[Stormeman100100](https://lichess.org/@/Stormeman100100). The book is compiled
into the engine from `book/stormeman.book`, a text file with one position per
line. Moves are picked at random in proportion to how many games they were played
in. Moves played fewer than three times are left out.

Exporting games requires a Lichess login. Either:

- log in, open <https://lichess.org/@/Stormeman100100/download>, save the PGN and
  run `scripts/update_book.sh path/to/games.pgn`, or
- set `LICHESS_BOT_TOKEN` and run `scripts/update_book.sh`.

Set the UCI option `OwnBook` to `false` to play without the book.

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

The bot is online while that terminal is open and the computer is awake and
connected. Press Ctrl-C to stop it after the current game, or twice to stop it
now. Starting the bot while it is already running stops the running copy first,
after its current game: two copies on one account keep disconnecting each other. To use a different token, delete
`lichess.token` and start it again.

Edit `lichess/config.yml` to change which challenges it accepts, then restart the
bot.

With 7 or fewer pieces on the board, the bot plays the move from Lichess's online
endgame tablebase instead of searching, as long as it has at least 10 seconds
left. This is set under `online_moves:` in `lichess/config.yml`.

### Challenging other bots

`scripts/run_bot.sh` only accepts challenges. To also have it challenge other
bots when it has been idle for five minutes, start it with:

```sh
scripts/run_bot_matchmaking.sh
```

The challenges it sends are set under `matchmaking:` in `lichess/config.yml`.
Lichess allows a bot 100 games a day against other bots, so lichess-bot warns
about this at startup.

## Measuring strength

`examples/match.rs` plays two UCI engines against each other from random openings:

```sh
cargo run --release --example match -- \
  "target/release/stormefish;OwnBook=false" \
  "stockfish;UCI_LimitStrength=true;UCI_Elo=2200" 100 100 6
```

The numbers are games, milliseconds per move and parallel games.

To test whether a change makes the engine stronger, add `--sprt <elo0> <elo1>`.
The match then runs a sequential probability ratio test and stops as soon as the
result is clear, with a 5% risk of either a wrong yes or a wrong no; `<games>`
becomes the most it will play:

```sh
cargo run --release --example match -- \
  "new-stormefish;OwnBook=false" "main-stormefish;OwnBook=false" 20000 100 4 --sprt 0 10
```

"H1 accepted" means the change gains about 10 Elo or more, "H0 accepted" that it
does not. Smaller differences need many more games: `--sprt 0 10` takes a few
thousand when the change is close to either, `--sprt 0 5` over ten thousand.

`scripts/gauntlet.sh` plays Stockfish at 2000, 2400 and 2800 and estimates
Stormefish's rating on Stockfish's scale; `--record` saves the result in
`docs/strength.md`.

## Full test

`scripts/full_test.sh` runs everything: build, `cargo test`, the puzzles, a
match against the engine on `main` (when the engine differs from it) and the
gauntlet. It takes about 30 minutes, or 3 to 5 with `--quick`, ends with a
summary and saves its output in `target/full-test/`.

```sh
scripts/full_test.sh --quick              # fast check while working
scripts/full_test.sh --record             # before a release; records the rating
scripts/full_test.sh --base origin/main   # compare with GitHub's main instead
```

Stockfish must be installed for the games (`sudo apt install stockfish`).

## Layout

| Path | Purpose |
| --- | --- |
| `src/search.rs` | Search and move ordering |
| `src/time.rs` | Time management: how long to think |
| `src/tt.rs` | Transposition table |
| `src/eval.rs` | Position evaluation |
| `src/book.rs` | Opening book lookup |
| `src/uci.rs` | UCI interface |
| `src/main.rs` | Starts the engine |
| `src/game.rs` | A game for a board page: position, legal moves and engine move as JSON |
| `src/clock.rs` | A clock that also works in the browser |
| `wasm/` | The WebAssembly build for web pages |
| `src/bin/bookgen.rs` | Builds the book from a PGN |
