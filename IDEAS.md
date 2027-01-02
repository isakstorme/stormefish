# Ideas for later

Features that might be added. Nothing here is decided or in progress.

## Analysis

Basic analysis already works in any UCI chess program: infinite search, `stop`,
evaluation, depth and best line. These would make it more useful:

- [x] **MultiPV:** show the best few moves with evaluations, not just one
- [ ] **MultiPV only as an option at compilation** (the user's idea): a build for games
      without it. Probably not worth it: when off, it costs a few instructions per depth,
      and no difference in speed could be measured on 2026-12-31. Chess programs would then
      need a build of their own for analysis.
- [ ] **More search info:** hash table usage (`hashfull`) and deepest line reached
      (`seldepth`)
- [x] **`searchmoves`:** analyse only chosen moves
- [ ] **Game review:** read a PGN and mark mistakes and blunders, with the better
      move
- [ ] **Analysis in the browser page:** evaluation bar and best lines in
      `examples/play.html`
- [x] **Multiple search threads:** deeper analysis in the same time, and a
      stronger bot

Start with the search info. Normal play should not change when MultiPV is off.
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
- [x] **Rating on the CCRL scale** (`.github/workflows/rating.yml`): play a few hundred games against each of 4 or 5
      open source engines with a CCRL blitz rating (2 minutes + 1 second) between
      about 2400 and 2900, and compute the rating that fits the results. More
      reliable than Stockfish at limited strength, which `scripts/gauntlet.sh` uses
      at much faster games than it was calibrated for. Use the versions CCRL rated,
      and a clock as close to theirs as time allows. Only run these engines: do not
      read their code. Do it again for each release.
- [ ] **Listed by CCRL:** ask the CCRL testers to rate a release, with a post on TalkChess (the
      user wants this soon, 2027-01-01). Best with the next release, since they cannot test
      every version. Before that:
      - [x] Programs for Windows and Linux (`.github/workflows/programs.yml`, 2027-01-01): made
            and tested for each branch `release-*` and each tag, with the same bench nodes
      - [ ] A release page on GitHub with both programs: the user publishes it
      - [ ] A match on Windows with Cute Chess, also with more threads and a large hash
      - [ ] A match with 40 moves per period, as in CCRL's 40/15 list
      - [ ] The comparison with other engines, below
      - [ ] A draft of the post, with a link to `ORIGINS.md`
- [ ] **Compare the code with other engines**, before asking CCRL to test Stormefish: a
      program compares it with Stockfish and a few engines in Rust, and shows only how similar
      they are, never their code. Rewrite a part that stands out. See `ORIGINS.md`.
- [ ] **Better opponents for the rating**, before v4.5: 8 to 10 engines from about 3500 to 3750
      on the CCRL blitz list, as many above Stormefish as below. With weaker opponents the
      estimate comes out too high. The user wants to know the real strength soon, but has not
      yet said to start (2026-12-29). Ready with 8 engines from 3525 to 3747, but no games
      were played yet (2027-01-01).
- [ ] **Gauntlet in Cute Chess:** measure Stormefish against many other engines, in a
      program that testers use too. The user wants this soon, but not yet (2026-12-28). It
      also checks for illegal moves, crashes and losses on time with 40 moves per period,
      as in CCRL's 40/15 list (hash 256 or 512 MB, no pondering, no own book). Fastchess
      is an alternative. Only run the programs: do not read their code. `rating.yml` can now
      do it at 120+1 (`mode=cutechess`), but waits for the user's permission to play.
- [x] **Checks on GitHub** (`.github/workflows/test.yml`): run the tests and bench on every pull request
- [x] **Matches on GitHub Actions** (`scripts/cloud_test.sh`): long matches slow down the computer. GitHub's
      standard runners are free for public repositories, so a workflow started by
      hand could split a match over many jobs and add up the results. SPRT needs the
      combined pair counts, so `examples/match.rs` must print them, and the total is
      checked after each round of jobs. First check the current limits on jobs and
      running time, and whether the terms allow long self-play runs. No secrets are
      needed: never give the workflow the Lichess token. Otherwise rent a server by
      the hour (Hetzner, AWS spot) and delete it afterwards.
- [ ] **OpenBench:** a website where engines are tested with SPRT on volunteers' computers,
      such as <https://chess.swehosting.se/> (18 engines on 2027-01-01, among them Stormphrax,
      akimbo and Carp). It also runs tunings and keeps networks. Either ask to join such a
      site, or run one for Stormefish alone. Not needed while GitHub's computers are enough.
      First find out who may join and how much computer time members give, and what the engine
      needs, such as a Makefile (<https://github.com/AndyGrant/OpenBench/wiki/Overview>).
      Every test there links to the code of an engine: never open those links.
- [ ] **Test dashboard:** a local web page (like `examples/play.rs`) that shows
      running and finished tests: for each candidate the games played, score,
      Elo with its interval, and the SPRT LLR over time against its bounds, plus
      the queue of tests waiting. The match tool would write its progress to a
      file the page reads. Afterwards, the history of all tests and their
      verdicts in one place.
- [x] **Opening suite for `examples/match.rs`:** `openings/lichess.txt`, 4,000
      balanced openings from games of strong Lichess players, used by
      `scripts/test_change.sh`. Random openings are still the default of the match
      tool itself.
- [x] **Slightly unbalanced openings:** a second set where one side is about +0.8 to
      +1.2 ahead. Tried on 2026-12-29 (branch `unbalanced-openings`): 51% draws instead of
      72%, but the results were not clearer after the same number of games. Try again when
      the engine is stronger and more games are drawn.

## Working with several agents

Claude Code can run agents with separate roles, each described in a file in
`.claude/agents/`. Trinity (see the neural network below) is developed this way.
The aim is independent judgement: an agent that wrote a change tends to overlook
its mistakes. Only matches decide whether a change is stronger.

- [ ] **Reviewer:** checks a change for bugs, and whether the bench and match
      results support what is claimed, before the pull request. It never edits. Add
      this one first.
- [ ] **Forecasts:** before each test, write down the expected Elo gain, and
      afterwards the result next to it. Shows how good the guesses are, and keeps
      failed ideas on record.
- [ ] **Scout:** suggests a few new ideas for this file, with sources, and never
      copies code from other engines. Only when asked: testing ideas takes longer
      than finding them.
- [ ] **Several coders at once:** independent changes, each in its own git worktree
      and branch. Run one match at a time, since matches compete for the processor.

Every agent uses extra Claude usage, so add a role only when it proves useful.

## Playing strength

- [ ] **Neural network evaluation (NNUE):** the first network gave +322 Elo at
      5+0.05. Steps 1 to 4 are done; next is step 5. Every trained network is saved in
      the `networks` release on GitHub. A small network replaces `src/eval.rs` and learns
      from positions with known scores. The cost: nobody can read why it likes a
      move. Its steps, each its own pull request:
      1. *Data:* tens of millions of positions with a score and the result of the
         game, 100 million or more later. Start with Stormefish against itself, with
         a fixed, small number of nodes per move and varied openings, so that the
         network is entirely its own: `examples/selfplay.rs` does this.
         It leaves out positions in check and those where the best move is a capture.
      2. *Training:* start small: 768 inputs (piece, colour and square) seen from both
         sides, one hidden layer of 128 to 256, one output. Use an existing trainer,
         such as bullet (Rust), after checking its license, and keep some games apart
         to measure the error. A rented graphics card for a few hours is likely
         enough for a small network; check prices first.
      3. *Engine:* whole-number arithmetic, with the hidden layer updated for each
         move instead of computed again. Plain Rust first, then AVX2, which handles 16
         of the numbers at a time: check for it when the engine starts, and keep the
         plain version for other processors. Tests must show that both give the same
         score, and that updating gives the same as computing from scratch. The weights, a
         few hundred kilobytes, are compiled into the program.
      4. *Test:* the quick test, then the slow test. Watch the speed: a network that
         judges better can still lose if it halves the nodes per second.
      5. *Repeat:* let the stronger engine make new data, train again, and try larger
         networks. Tune the margins for pruning in the search again, since they depend
         on the scale of the evaluation.

      Later, compare with a network trained on the published self-play games of
      Leela Chess Zero. Trinity (<https://github.com/ayman803/trinity>), also in Rust,
      reports +218 Elo against its previous version from changing to them, its
      largest gain. Check the license of the data first. The knowledge would then
      come from Leela, so say so in the README. Trinity is GPL: do not copy its code.
      The positions with Stockfish evaluations from Lichess (CC0) are another option.

      More to try: several output layers, chosen by the number of pieces, and far more
      positions. Rust-In-Pieces uses 512 hidden values, 8 output layers and 3 billion
      positions, and reports about +13 Elo from its last 0.5 billion.

      Data that already exists: the larger network is trained on positions from
      Stormefish's own games first. The user decided on 2026-12-27 to go on soon after
      that with the open data of Leela Chess Zero (<https://lczero.org/>), which the
      engine Cinder trains on with bullet. Its licence is
      the Open Database License (<https://storage.lczero.org/files/training_data/LICENSE.txt>).
      As read on 2026-12-27 (not legal advice): the engine stays MIT, a network made from it
      needs a notice that names the data and its licence, and the scripts that convert or
      select positions must be public. Decide on the format and which part to use, and
      compare both networks in a match.

      **An own network from zero** (the user's decision on 2027-01-02, for after the Leela work
      that has been started): the present `own-games` network is free from Leela, but a third
      of its positions, seeds 2 and 3, were scored by the old hand-written evaluation, with
      tables from PeSTO and king safety fitted to Stockfish. So make new data, in rounds:
      1. Round 0 knows only the rules. To decide: a network with random weights, where only the
         results of the games teach something at first, or simple piece values (1, 3, 3, 5, 9),
         which is faster but a little human knowledge.
      2. Train a small network on those games, let it play the next round, and train again. Early
         rounds need few positions and more weight on the result; later ones more positions, a
         larger network and less weight on the result. Never add seeds 2 to 7.
      3. Openings: random moves from the start position instead of `openings/lichess.txt`, so
         that no human games are in the data. `examples/selfplay.rs` needs an option for that.
      4. After each round, a short match against the round before and the present `own-games`
         network, which is kept to compare with. Stop a round early when it gains nothing.
      5. When it is better than the present one, it takes its place. Then tune the search for it.

      The methods for search stay as they are. They were partly chosen in matches with Leela's
      network, so say that openly in `ORIGINS.md`.

      Fine-tuning, not tried yet: train the finished network for a few more rounds with
      small steps, on positions from Stormefish's own games or on newer data. Do it when the
      structure is settled. Never start the `own-games` network from Leela's.

      Two networks in one repository (the user's wish on 2026-12-27): the normal one is
      trained on Leela's data, for strength, and another only on Stormefish's own games.
      Everything else is shared. Choose at build time, for example with a Cargo feature
      `own-games` that also sets the size and scale, and let the tests cover both.
      Done on 2026-12-28. Rule: both networks have the same structure, and only their
      size and scale differ. If the structure changes, train both again. If that would
      need two versions of the code, move `own-games` to a branch of its own, and merge
      the search changes into it now and then. Ask the user first: they want to keep
      maintaining it (2026-12-28), and maybe later in its own repository.
      The largest possible hidden value is now 98% of what an i16 holds, so a later
      network can fail the test `numbers_stay_in_range`. Then limit the weights in training.

      After that, larger inputs, each tested on its own:
      - *King position:* done for the normal network on 2026-12-28 (+36 Elo), not yet for
        `own-games`. With king buckets, the board is divided into areas, and each area
        has its own weights for the king standing there. Mirroring the board when the
        king is on one half saves half of the weights. This needs many more positions,
        and the hidden values must be computed again when the king changes area. See
        <https://www.chessprogramming.org/NNUE>. There are 6 areas
        (`src/king_buckets.rs`).
      - *Attacks:* also tell the network which piece attacks or defends which. A larger
        step, and slower to update. Cinder measured +33 Elo at 40+0.4 for it
        (<https://github.com/brunocodutra/cinder/pull/1158>).
        Measured on 1,811 positions from the bot's games, all legal moves (2026-12-30): a move
        changes 2.05 inputs now. If each piece also tells whether it is attacked and whether
        it is defended, 4.74. If each pair of attacker and target is an input, 6.41, with 21.8
        of them active. The attacks of both sides take 24 ns. Try the first way first: four
        times as many inputs of the same kind, so little new code in the engine and trainer.
        Speed in the engine (branch `attack-inputs`, with copied weights, so the same search):
        33% slower with attacked and defended, 22% with only attacked, 15% with one state for
        attacked and not defended (29%, 19% and 11.5% with the newer code). The trainer knows
        all three (`ATTACKS`). On 2027-01-02, a full training with `hanging` had a 2.1% lower error
        but was about 17% slower, and got -7 (-20 to +6) in the quick test: dropped (branch
        `leela-hanging`). To try it again, first make it faster, or combine it with small
        layers if those win, since an input that costs time then may be worth more.
      - *More layers:* now the 1024 hidden values of each side go straight to the score. Put two
        small layers in between, such as 16 and 32 values, so that the network can combine
        what it sees, such as an open king and an enemy queen nearby. The idea is described on
        <https://www.chessprogramming.org/NNUE>. A wider network (1536) and newer or more
        games did not help on 2026-12-29 and 30, so the structure may now be the limit.
        Guess: +10 to +40 Elo, not measured. The most work of these: new code in the trainer
        and the engine. The small layers are computed again for every evaluation, so measure
        the speed first, with made-up weights, before a full training. Test it apart from the
        attacks. `own-games` needs the same structure, so train both (see the rule above).
        Speed measured on 2027-01-01 with made-up weights (commit `38c3994` of
        the branch `network-layers`, command `bench-layers`), on a laptop that was not quite quiet. It depends on how many groups of
        4 inputs are not all zero: with 16 values 7 to 9% slower at 10% of them, 17% at 30% and
        21% at 50%; with 8 values 5%, 11% and 14%. So it is not too slow to try. The
        trainer and the engine know this structure now (`LAYERS=8` or `16`, same branch, not
        merged). In short trainings on 2027-01-02, 8 values had a 2.4% lower error and 16 a 1.7%
        lower one, but 66% of the groups were not zero, so the engine was 16% and 23% slower.
        After a full training with 8, the error was 5.1% lower and the engine 16% slower, but it
        got -10 (-23 to +2) in the quick test, and no better with other score sizes: dropped
        (branch `leela-layers8`). The reason is not known. To find out, play it with fixed
        nodes, which shows whether its judgement or its speed is at fault. Two suspects: its
        scores of won positions stop at about 850 centipawns, and the search is tuned for the
        old network. For more speed, make more groups zero: put hidden values that are often
        zero together next to each other (this changes no score), or reward zeros in training.
      - *Fixed nodes:* also test a new network with a fixed number of nodes per move, such
        as 25,000, as Cinder does. That separates its quality from its speed.
      - *More positions first:* with the 36 million positions of the first network, 256 hidden
        values had the same error on other games as 128, and 512 a larger one (see the log in
        `training/README.md`).

      The bots of the engine Esper, rated about 3000 in bullet, describe 16 king buckets
      with mirroring, attacks, 1024 hidden values and outputs chosen by material in their
      Lichess profiles (<https://lichess.org/@/Devilfish3030>, read on 2026-12-27).

      Document where data and weights come from, and keep the training settings in
      the repository, so a network can be made again. Cloud matches (above) would help.
- [ ] **Build the bot for its own processor:** `scripts/run_bot.sh` makes a general
      build, while `scripts/install_engine.sh` uses `-C target-cpu=native`, which
      allows newer instructions such as counting pieces directly. A first try with the
      bench gave -5% to +10% speed, but a game was running (2026-12-26). Measure again
      with nothing else running, and also after the neural network, where the compiler
      can use AVX2. The bench must give the same nodes.
- [ ] **Raspberry Pi:** the user wants a version for it later. Start with the same engine:
      build it on a Pi 5, compare `bench`, and write the network's output and update for its
      processor (NEON), since the fast versions are for AVX2. Then find the best number of
      threads and network size with matches on the Pi. Cinder has about 3000 in bullet on
      Lichess with 2 threads on a Pi 5 (<https://lichess.org/@/cinder-bot>, 2026-12-27).
      Make it a project of its own only if it should differ from Stormefish.
- [ ] **Profile-guided build (PGO):** the compiler records which code the engine uses most,
      and builds it again with that knowledge. Rust-In-Pieces reports about +15 Elo
      (<https://github.com/tam137/Rust-In-Pieces/releases>). Tried on 2026-12-27 and
      **6% slower** here: 4% fewer instructions, but 33% more wrongly predicted branches,
      partly in `pick` in `src/search.rs`. The script is on the branch `pgo-build`. Worth
      trying again on another processor, or after `pick` works without branches.
- [x] **Use more of the clock with an increment:** on 2026-12-27 the bot ended three
      games of 300+2 with 160 to 229 seconds left, and its clock grew late in the game.
      In [LtJwEz3H](https://lichess.org/LtJwEz3H) it missed 16. Bxh6 after 6 seconds
      (Stockfish: +2.7 against +1.5). With the same clock and 4 threads, it played
      Bxh6 in three of four repeats, so the choice was close and partly chance. Try a larger share of the clock for each move in
      `Limits::budget`, such as 1/22 instead of 1/30. The quick test cannot measure
      this: play the full test.
- [ ] **Low clock without increment:** with the bot's 200 ms `Move Overhead`, the
      engine gets only about 1 ms per move below roughly 6 seconds. Find a better
      balance between strength and losing on time. Test with a clock
      without increment, such as `10+0`. In six lost 1+0 games on 2026-12-27, the
      bot still had 13 to 24 seconds left when it was mated.
- [x] **King danger** (`src/eval.rs`): open files, pawn storms, weak squares next to
      the king and safe checks, with weights fitted to Stockfish's evaluations.
      Penalising missing pawns in front of the king with hand-picked weights did not
      help (+1 to +4 Elo at half and normal strength, about -45 at double), and
      weights fitted to game results lost (-8 and -27 Elo).
- [x] **Pondering:** think during the opponent's time. After its move, the engine
      searches the position after the reply it expects. If that reply comes, the time
      spent was free; if not, the transposition table still keeps some of the work.
      It is on for the bot (`ponder: true` in `lichess/config.yml`) and off everywhere
      else; CCRL also tests without it. In a check of 20 games at 2+0.02, 69% of the
      guesses were right.
      - *Not measured yet:* how much it gains. Play `;Ponder=true` against the same
        engine without it, with two cores for each game.
      - *Tried:* 1.5 times as long for each move when pondering, since part of it is free
        (`ponder-time`): +1 Elo (-4 to +7) in 3,024 games at 5+0.05, so not merged. If it is
        tried again, do it at a longer time control, or only with an increment.
- [x] **An opening book of its own** (since 2026-12-30, now 5,700 positions, only for
      the bot; make it again after a new network, and larger if it helps): positions that Stormefish has searched in
      advance, so it saves time in the opening and still plays its own moves. On
      Lichess it now plays without a book, and spent about 5 seconds a move in the
      opening of a 3+1 game. Do this after the next network, since a stronger engine
      needs a new book.
      - *Run (the user's wish on 2026-12-28):* on Kaggle, on processors only, once the
        network trained on Leela's games is final. About 20 hours by the estimate for the
        laptop, so two or more sessions: save the book as output, and give it to the next
        session to continue. Use the same version of the engine in all of them.
      - *Positions:* start from the first position. For Stormefish's turns, follow its
        best moves; for the opponent's, the moves played most often in the Lichess
        database, so that no time goes to positions that never happen.
      - *Search:* long, such as 30 seconds a position. Scoring the other good moves
        doubles that, so 5,000 positions take about 20 hours with 4 searches at a time.
      - *Choice:* save the scores, and pick at random among moves that are almost as
        good as the best, so that opponents cannot repeat a won game.
      - *Test:* with a clock, with against without this book, from the first position.
        The usual matches start after the opening, so they cannot show it. Expect a
        small gain.
- [ ] **More choice early in the book, less later** (the user's idea, 2027-01-01): in the first
      moves, a wide choice makes the games varied and costs little. Later, play only the best
      moves, and use the time for more positions instead. For example up to 5 moves at most 25
      centipawns worse in the first 5 moves, and after that up to 2, at most 10 worse. Now it
      is 5 and 25 everywhere. `examples/build_book.rs` can do it since 2027-01-01 (`early=5
      late_moves=2 late_margin=10`). The bot's book was thinned out
      with it at 3,500 positions, and continued with these limits.
- [ ] **A book without the Lichess database** (the user's wish for later, 2027-01-01): now the
      engine alone chooses and scores Stormefish's moves, but the moves that people play decide
      which replies the book prepares for. Instead, the engine could choose the opponent's
      moves too: the best few, with a wider margin than for its own, such as 50 centipawns.
      Then the book is entirely its own. It costs more searches, since the opponent's
      positions are searched too, and it has no answer to common moves that the engine finds
      weak. Against other bots that may matter little. Compare both: for how many moves the
      bot stays in the book in its real games.
- [ ] **Work on the book on the server when the bot is done for the day** (the user's idea,
      2027-01-01): Lichess lets a bot play 100 games a day against bots. At about 200 positions
      an hour with 4 searches at a time, a free hour helps a little every day. It has to stop
      at once when a game starts, since people can still challenge the bot, and it must never
      change the book that the bot is using. On 1 January the bot would reach 100 games only
      about an hour before the end of the day (UTC), so Kaggle's free processors do much more.
- [ ] **Endgame tablebases in the search:** look up endings with up to 5 pieces while
      searching (Syzygy files, about 1 GB on disk), so the engine sees early that a trade
      wins or draws. The bot already plays endings with 7 pieces or fewer from Lichess's
      online tablebase, but only once they are on the board: it is too slow for the search.
      With 6 pieces the files take about 150 GB, and with 7 about 18 TB. Expect 0 to +5 Elo,
      so not soon. An option with the folder, off by default. Do not read the code of other
      engines for it: use a library after checking its licence, or a description of the format.
- [ ] **Better time management** (`src/time.rs`): how long to think now depends
      only on the clock, not on the position. Things to try, one at a time:
      - Stop earlier when the best move has stayed the same for several depths,
        and think longer when it keeps changing.
      - Think longer when the score has dropped since the previous depth.
      - Stop earlier when nearly all nodes went into the best move, so another
        move is unlikely to replace it.
      - Tune the numbers: planning for 22 more moves, three quarters of the
        increment, the soft limit (3/5 of the target) and the hard limit (3 times
        the target, at most a quarter of the clock).

      Test with a clock (the default): a fixed time per move cannot show any of
      this.
- [x] **Richer evaluation:** pawn structure, king safety and mobility
- [ ] **Better transposition table** (`src/tt.rs`): small changes, each tested on its own:
      - *Store the network's score:* a position that comes back is then not evaluated
        again. An entry uses 42 of its 64 bits, so there is room. If no other scores
        change, the bench must give the same nodes, only faster.
      - *Save in the quiescence search:* it reads the table but never writes to it.
      - *What to keep:* a new entry always replaces the old one. Keeping deeper entries
        in a table with one slot for each key gave -5 Elo (see "Tested and left out").
        Try a few slots for each key, and replace the least useful one. Test with a
        table that fills up: a small `Hash`, or longer games.
        Four slots (`tt-buckets`), by depth and age, gave -5 (-11 to +2) on 2026-12-30, and 0
        with a small table. So expect little from the others:
        - keep an exact score or a deeper entry of the same position, unless it is old
        - count exact scores and those with a move as more useful
        - another weight for age than 4 plies for each search
        - three slots of a smaller size in 32 bytes, so that more entries fit
- [ ] **Better late move reductions** (`src/search.rs`): the formula, about 0.5 +
      ln(depth) * ln(move number) / 2, was chosen with the hand-written evaluation. Its
      numbers were tuned on 2026-12-29 and hardly changed. Reductions depend
      on depth, so test at 5+0.05 and then at 20+0.2, one change at a time:
      - *The formula:* try reducing a little more and a little less. The network judges
        positions better, so more may now be right.
      - *Is the position improving?* Reduce more when the evaluation is not better than
        at our previous move, two plies earlier. The same answer can adjust late move
        pruning and the futility margins.
      - *Expected cut nodes:* reduce more where a move is expected to beat beta soon.
        The search must then pass on which kind of node it expects.
        One ply more gave +1 (-4 to +5) on 2026-12-30: not merged (`lmr-cut-node`).
      - *Captures that lose material:* only quiet moves are reduced now. Reduce these
        too, but less.
        Half as much gave -8 (-20 to +3) in the quick test on 2026-12-29.
      - *After a reduced move does well:* search it one ply deeper than normal when it
        beat alpha by a lot, and one less when only just.
      - *History:* reducing by the history score gave about -1 Elo at 50 ms per move with
        the old evaluation. Try again only after continuation history, which knows
        more about each move.
        Tried on 2026-12-29 with the network: +3 (-1 to +8) with up to two plies, -16 with a
        stronger effect. Add it at the next tuning, with its strength as one of the numbers.
- [x] **Correction history:** remember how far the static evaluation was from the result of
      the search, for each pawn structure, and correct the evaluation by it the next time.
      Every pruning rule uses the evaluation, so they all become more reliable. See
      <https://www.chessprogramming.org/Static_Evaluation_Correction_History>.
- [ ] **Capture history:** order captures also by how well the same capture did before, and
      not only by the pieces. Quick test on 2026-12-28: -2. Try again with a new network.
- [ ] **More from the singular search:** stop at once when several moves beat beta
      (multi-cut), and extend by two plies when the table move is better by far. Lost on
      2026-12-28 (-7 in the full test). Try again with a new network.
- [x] **ProbCut:** stop when a shallow search of a good capture beats beta by a margin.
      +7 Elo on 2026-12-30. The margin and depths were not tuned: add them at the next tuning.
- [ ] **Tune the search parameters**, after the neural network, since the margins
      depend on the scale of the evaluation:
      - First test each pruning rule in `src/search.rs` by removing it, one at a time,
        with the quick test. With the evaluation of version 3, none of the four tried
        gained: razoring -42 Elo (-91 to +5), hopeless captures in quiescence search
        +1 (-21 to +24), futility pruning -24 (-57 to +8), late move pruning -23
        (-70 to +24). Not tried: exchange pruning and reverse futility pruning. On
        2026-12-29, in the quick test: without the reduction for a missing table move -20,
        futility margins twice as wide -17. Trinity reports about +60
        each from removing razoring and quiescence futility pruning.
        Both tried again on 2026-12-29 with the present network: without quiescence futility
        +12 (merged), without razoring -16.
      - Then tune the numbers automatically with SPSA: change all of them a little at
        random, play a few games, move towards the side that wins, and repeat. It
        takes tens of thousands of fast games, so run it in the cloud. Confirm the
        result with a match. The program is there (`scripts/cloud_tune.sh`).
      - Tuned numbers fit the network they were tuned with, so this is where the normal
        and the `own-games` version should go separate ways: each with numbers of its own.
        Decided on 2026-12-29: two lists in `src/params.rs`, and everything else shared.
      - Done for the normal version on 2026-12-29 (+18 Elo at 5+0.05).
      - **Still to do: tune the `own-games` version**, which has the old numbers. Wait until
        its next network, because a new one would need it again. Spread it over two days
        to stay within the daily limit on GitHub, or run it on a server.
      - After that, play the ideas again that lost or gained nothing with an earlier
        network: multi-cut, extending by two plies, and capture history. The search and
        the evaluation depend on each other, so improve them in turns.
        After a new network, also test without each rule that is in the search now, one at a
        time: ProbCut, razoring, reverse futility, futility and late move pruning. On
        2026-12-29, futility pruning of captures had become harmful with a newer network.
- [ ] **Automatic weight tuning** (`examples/`, Texel tuning): the piece values and
      square tables are the published PeSTO ones, and most other evaluation weights
      were chosen by hand. Tune them all together, king danger included:
      - The usual method (<https://www.chessprogramming.org/Texel%27s_Tuning_Method>)
        uses about 64,000 fast games of the engine against itself, takes nearly all
        positions, scores them with quiescence search, and fits the weights to who
        won. Its author gained about 100 Elo over several rounds. A fixed number of
        nodes per move would make the games cheap.
      - Compare with fitting to the Stockfish evaluations in the Lichess database
        (CC0), which worked for king danger. Results of human games did not: the
        weights came out too large.
      - Keep some games apart to check for overfitting, and let a match decide
        between the sets of weights.

      Do this only if the evaluation stays hand-written: a neural network (above)
      would replace these weights.

      Add missing terms first: tuning only adjusts what the evaluation already looks
      at. Tune again after adding terms.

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

- [x] **Singular extensions:** when the table move is much better than every
      other move (a reduced search excluding it fails low), search it one ply
      deeper. The largest gain of these in strong engines, but needs a search
      with an excluded move and careful tuning.
- [ ] **Passed pawn push extension:** extend pawn moves to the seventh rank.
- [ ] **One-reply extension:** extend when the side to move has a single legal
      move.
- [ ] **Recapture extension:** extend a recapture on the square just captured
      on. Mostly made unnecessary by quiescence search and SEE, so expect little.

### Contempt

- [ ] **An option `Contempt`, 0 by default:** score a repetition or another draw as slightly
      bad (such as -20), so that the bot avoids draws against weaker opponents. Only on for
      the bot, and only when the opponent has a lower rating, with 0 or the opposite sign
      against stronger ones. On 2026-12-28, 31 of its 139 blitz games were draws, against
      opponents rated 2367 on average.
      In 108 rated games against bots on 30 and 31 December (v4.5 in most), 69 were draws,
      but only 9 of them against bots rated 50 or more below it, and 5 of those were
      repetitions. 45 were against bots rated 50 or more above it, where a draw gains rating.
      So the gain is small now, and grows as its own rating rises.
      - *Test:* playing against itself cannot show the gain. Play it against engines that
        are 100 to 300 Elo weaker, with and without the option, and check that it loses
        nothing against equal ones.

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
