# Stormefish

A UCI chess engine in Rust that plays on Lichess through lichess-bot. See
README.md for the layout, setup and everyday commands.

## Commands

- Build: `cargo build --release`
- Test: `cargo test --release`
- Nodes and speed on fixed positions: `cargo run --release --bin stormefish -- bench` (same nodes means the search is unchanged)
- Check the move generator: `cargo run --release --bin stormefish -- perft 5` (4865609)
- Compare strength: `cargo run --release --example match -- "<engine A>" "<engine B>" <games> <time> [threads] [--sprt <elo0> <elo1>]` (`<time>`: a clock like `5+0.05` in seconds, or ms per move)
- Test an engine change against `main` with SPRT: `scripts/test_change.sh` (`--quick` first, to look for a big gain)
- The same on GitHub's computers, for a pushed branch: `scripts/cloud_test.sh` (`--quick` first); only to test Stormefish, see the README
- Rating against Stockfish, before a release: `scripts/gauntlet.sh --record`
- Rebuild the opening book: `scripts/update_book.sh <games.pgn>`

## Git

- Do not commit to `main` directly, except for typos and small README fixes.
  Use a separate branch, push it, and give the user the pull request link.
- The user merges. Commit and push only when asked.
- Run the tests before committing.
- For changes to search or evaluation, run `scripts/test_change.sh` and put the
  result in the commit message. "Which test to run" in README.md tells which changes,
  and every release, also need longer games.

## Rules

- Never commit or print the Lichess token (`lichess.token`).
- Opening book weights are the number of games in which Stormeman100100 played
  the move. Do not filter or reweight moves by result or engine evaluation.
- Never read the source code of other chess engines or move generators, online or on
  disk, and tell subagents the same. Their documentation, release notes and test
  results are fine, and so are articles and papers, including short code examples
  that explain a method, such as those on chessprogramming.org. Running another
  engine as an opponent is fine. If you see engine code by accident, stop and tell
  the user.
- Never copy code from other chess engines, whatever their license, and do not
  translate or lightly rewrite it. Published ideas and methods are fine: write the
  code from scratch and name the source in a comment or in `OVERVIEW.md`. The same
  goes for numbers, such as evaluation tables, and for networks and training data:
  say where they come from, and check the license.
- The repo is MIT licensed, so check the license before adding a dependency.
- `lichess/config.yml` is the bot's configuration. `scripts/run_bot.sh` copies it
  into the `lichess-bot/` checkout, so changes need a restart. Do not restart the
  bot during a game.
