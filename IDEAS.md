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

## Documentation

- [ ] **Technical specification:** a document, beyond `OVERVIEW.md`, detailed
      enough to rebuild an engine that plays the same moves. For every component
      the exact algorithm, order of operations, formulas and constants, with
      pseudocode where prose is ambiguous. Most detail for the search (move
      loop, every pruning, reduction and extension rule with its conditions,
      move ordering scores, table packing and replacement, time budget) and the
      evaluation (every term, its weights, tapering, and how scores combine).
      Check it by comparing a few hand-worked positions with the engine's
      output, and keep it in step with the code: a search or evaluation change
      updates the specification in the same pull request.

## Testbench

- [x] **Bench command:** `stormefish bench` searches fixed positions and prints
      nodes and speed, to show whether a change affects play or speed
- [x] **Real time controls in `examples/match.rs`:** a clock such as `5+0.05`, now
      the default in `scripts/test_change.sh`. Losses on time are counted
      separately.
- [x] **SPRT in `examples/match.rs`:** play until the result is statistically
      clear, instead of a fixed number of games
- [x] **`scripts/test_change.sh`:** compare a branch with `main` using a match,
      and print a summary for the commit message
- [ ] **Bench in `scripts/test_change.sh`:** print the nodes and speed of both
      engines before the match
- [x] **Tactical test suite:** count how many positions with a known best move are
      solved
- [x] **Rating ladder:** estimate Elo against Stockfish at several strengths
- [ ] **Checks on GitHub:** run the tests and bench on every pull request
- [ ] **Test dashboard:** a local web page (like `examples/play.rs`) that shows
      running and finished tests: for each candidate the games played, score,
      Elo with its interval, and the SPRT LLR over time against its bounds, plus
      the queue of tests waiting. The match tool would write its progress to a
      file the page reads. Afterwards, the history of all tests and their
      verdicts in one place.
- [ ] **Opening suite for `examples/match.rs`:** a fixed file of a few thousand
      realistic openings, read with `--openings <file>`, instead of eight random
      moves (which give unrealistic positions, are filtered by our own
      evaluation and differ every run). Build it from the Lichess game database,
      which is CC0: positions after 8 to 12 moves of strong players' games,
      without duplicates, kept when Stockfish finds them balanced. A second,
      slightly unbalanced set (one side about +0.8 to +1.2) gives fewer draws, so
      SPRT decides in fewer games. Keep random openings as the default.

## Playing strength

- [ ] **Low clock without increment:** with the bot's 200 ms `Move Overhead`, the
      engine gets only about 1 ms per move below roughly 6 seconds. Find a better
      balance between strength and losing on time. Test with a clock
      without increment, such as `10+0`.
- [ ] **King shelter** (`src/eval.rs`): king safety only counts attacks on the
      squares around the king, not how open its position is. Add, one at a time:
      - a penalty for missing or advanced pawns in front of the king;
      - a penalty for open and half-open files on and next to the king's file,
        larger while the opponent has rooks and a queen.

      Example: <https://lichess.org/h4AdusH0>, where 14. Qxb7 opened the b-file
      to Stormefish's own king. At depth 22 it gave -0.10, Stockfish -3.1 after
      the move. `r2q1rk1/pp3pbp/4b1p1/2pQn3/5B2/2NP3P/PP3PP1/2KR1B1R w - - 2 14`
- [ ] **Better time management** (`src/time.rs`): how long to think now depends
      only on the clock, not on the position. Things to try, one at a time:
      - Stop earlier when the best move has stayed the same for several depths,
        and think longer when it keeps changing.
      - Think longer when the score has dropped since the previous depth.
      - Stop earlier when nearly all nodes went into the best move, so another
        move is unlikely to replace it.
      - Tune the numbers: planning for 30 more moves, three quarters of the
        increment, the soft limit (3/5 of the target) and the hard limit (3 times
        the target, at most a quarter of the clock).

      Test with a clock (the default): a fixed time per move cannot show any of
      this.
- [x] **Richer evaluation:** pawn structure, king safety and mobility
- [ ] **Automatic weight tuning** (Texel tuning): the piece values and square
      tables are the published PeSTO ones, and the other evaluation weights were
      chosen by hand. Tune them together instead:
      - Collect several hundred thousand quiet positions with the result of their
        game, for example from the Lichess database (CC0). Take only a few per
        game, and keep some games apart to check for overfitting.
      - Adjust all weights to make the evaluation, turned into an expected score,
        predict the results as well as possible.
      - Confirm the new weights with a match.

      Add missing terms such as king shelter first: tuning only adjusts what the
      evaluation already looks at. Tune again after adding terms.

- [x] **Own move generation, step 1:** our own board and legal move generator
      next to cozy-chess (`src/position.rs`, `src/movegen.rs`), proven correct
      with perft. In perft about 5% faster than cozy-chess, or 20% when the last
      move is only counted (2026-12-22).
- [x] **Own move generation, step 2:** the engine and tools use it, and
      cozy-chess is only for the tests. The bench is about 9% faster per node
      (2026-12-23).
- [ ] **Faster and staged move generation:** things cozy-chess does
      not offer: generating the table move first, then captures, then quiets,
      only as needed, and incremental evaluation updated as moves are made. Check
      with perft and the bench.

### Tested and left out

SPRT [0, 10] against `main` at 50 ms per move, 1 thread, `Move Overhead` 0
(2026-12-21). Worth trying again only in a different form, or once the engine
has changed a lot:

- **Counter-move heuristic** (the quiet move that last refuted the opponent's
  move, ordered after the killers): about +2 Elo after 3,600 games, stopped
  undecided. Cut nodes at fixed depth by 6%, but did not win games.
- **Adaptive null move reduction** (`+ min((eval - beta) / 200, 3)`): -11 Elo
  (95% -27 to +5), rejected after 1,240 games.
- **Depth-preferred table replacement with ageing** (keep an entry from the
  current search unless the new one is exact or at most two plies shallower):
  -5 Elo (95% -18 to +9), rejected after 1,794 games.
- **History-based late move reductions** (`r -= history / 4096`, so up to
  about two plies less for quiet moves with a good history and more for bad
  ones): about -1 Elo after 1,500 games, stopped undecided.
- **Passed pawn terms** (free path, protected passer, rook behind, unstoppable
  passer): none better than `main` in 400 games each.

Not tested yet: using the table score in place of the static evaluation for
pruning decisions (written, but there was no time left to test it), and
continuation history for move ordering.

### Search extensions

The search extends checks by one ply, and quiescence search follows captures
past the horizon. These extensions are missing; test each with SPRT against
`main`:

- [ ] **Singular extensions:** when the table move is much better than every
      other move (a reduced search excluding it fails low), search it one ply
      deeper. The largest gain of these in strong engines, but needs a search
      with an excluded move and careful tuning.
- [ ] **Passed pawn push extension:** extend pawn moves to the seventh rank.
- [ ] **One-reply extension:** extend when the side to move has a single legal
      move.
- [ ] **Recapture extension:** extend a recapture on the square just captured
      on. Mostly made unnecessary by quiescence search and SEE, so expect little.

### Draw rules

Exact rules matter little for strength (no match would show these), but they
make the search's draws match the game's.

- [x] **En passant in repetitions:** the position hash includes en passant only
  when a legal capture exists, so a position where it was possible does not count
  as repeated when it comes back without it.
- [ ] **Bishops on the same colour:** `insufficient_material` only knows king
  against king with at most one minor piece. King and bishop against king and
  bishop, with both bishops on squares of the same colour, can never be
  checkmate either, and Lichess calls it a draw at once (as it does with any
  number of bishops, all on one colour, and no other pieces).

## Code layout

Moves only: play must not change. Confirm with the bench, the same moves and node
counts before and after, so no match is needed. Do it when no engine change is
waiting in another branch, to avoid conflicts.

- [x] **`src/time.rs`:** move `Limits` and `budget()` (how long to think, given
      the clock) out of `src/search.rs`. The stop check during a search
      (`out_of_time`) stays in the search.
- [x] **`src/tt.rs`:** move the transposition table (`Entry`, `Table`, packing)
      out of `src/search.rs`.
- [x] **`src/uci.rs`:** move the UCI protocol out of `src/main.rs`, including the
      choice between book and search and the "out of book" message.
- [x] **`examples/match.rs` and `Move Overhead`:** it sends `go movetime`, and the
      engine subtracts its default 50 ms overhead, so "100 ms per move" is really
      about 50 ms and "50 ms" is almost nothing. Set the overhead to 0 for both
      engines.

Name files after one job each, not after a theme like `game.rs`, which tends to
collect unrelated code.
