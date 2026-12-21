# Stormefish

A UCI chess engine in Rust that plays on Lichess through lichess-bot. See
README.md for the layout, setup and everyday commands.

## Commands

- Build: `cargo build --release`
- Test: `cargo test --release`
- Compare strength: `cargo run --release --example match -- "<engine A>" "<engine B>" <games> <ms per move> [threads] [--sprt <elo0> <elo1>]`
- Everything (build, tests, puzzles, games): `scripts/full_test.sh` (`--quick` for a fast run)
- Rating against Stockfish: `scripts/gauntlet.sh`
- Rebuild the opening book: `scripts/update_book.sh <games.pgn>`

## Git

- Do not commit to `main` directly, except for typos and small README fixes.
  Use a separate branch, push it, and give the user the pull request link.
- The user merges. Commit and push only when asked.
- Run the tests before committing.
- For changes to search or evaluation, play a match against the version on
  `main` and put the result in the commit message.

## Rules

- Never commit or print the Lichess token (`lichess.token`).
- Opening book weights are the number of games in which Stormeman100100 played
  the move. Do not filter or reweight moves by result or engine evaluation.
- The repo is MIT licensed, so check the license before adding a dependency.
- `lichess/config.yml` is the bot's configuration. `scripts/run_bot.sh` copies it
  into the `lichess-bot/` checkout, so changes need a restart. Do not restart the
  bot during a game.
