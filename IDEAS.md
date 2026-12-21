# Ideas for later

Features that might be added. Nothing here is decided or in progress.

## Analysis

Basic analysis already works in any UCI chess program: infinite search, `stop`,
evaluation, depth and best line. These would make it more useful:

- [ ] **MultiPV:** show the best few moves with evaluations, not just one
- [ ] **More search info:** hash table usage (`hashfull`) and deepest line reached
      (`seldepth`)
- [ ] **`searchmoves`:** analyse only chosen moves
- [ ] **Game review:** read a PGN and mark mistakes and blunders, with the better
      move
- [ ] **Analysis in the browser page:** evaluation bar and best lines in
      `examples/play.html`
- [x] **Multiple search threads:** deeper analysis in the same time, and a
      stronger bot

Start with the first three. Normal play should not change when MultiPV is off.
The bench command below can confirm that, so build it first.

## Testbench

- [ ] **Bench command:** `stormefish bench` searches fixed positions and prints
      nodes and speed, to show whether a change affects play or speed
- [ ] **Real time controls in `examples/match.rs`:** it only uses a fixed time per
      move now, so time management is never tested. Count time losses separately.
- [ ] **SPRT in `examples/match.rs`:** play until the result is statistically
      clear, instead of a fixed number of games
- [ ] **`scripts/test_change.sh`:** compare a branch with `main` using the bench
      and a match, and print a summary for the commit message
- [x] **Tactical test suite:** count how many positions with a known best move are
      solved
- [x] **Rating ladder:** estimate Elo against Stockfish at several strengths
- [ ] **Checks on GitHub:** run the tests and bench on every pull request

## Playing strength

- [ ] **Low clock without increment:** with the bot's 200 ms `Move Overhead`, the
      engine gets only about 1 ms per move below roughly 6 seconds. Find a better
      balance between strength and losing on time. Needs real time controls in
      the match runner to measure.
- [x] **Richer evaluation:** pawn structure, king safety and mobility
