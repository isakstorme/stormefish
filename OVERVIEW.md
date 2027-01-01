# Code overview

How Stormefish thinks: which techniques it uses, why, and in which file. For setup and
everyday commands, see [README.md](README.md). The scripts, tests and matches are
described in [docs/tools.md](docs/tools.md).

## How a move is made

1. `src/uci.rs` reads UCI commands and keeps track of the position and the
   earlier positions of the game. `src/main.rs` only starts it.
2. On `go`, it looks the position up in a book of positions searched in advance
   (`src/searched_book.rs`), if it was given one. If the position is there, a book move is
   played at once.
3. Otherwise it starts a search (`src/search.rs`) on a separate thread, with a
   time budget from `src/time.rs`.
4. The search looks ahead through possible moves and scores the resulting
   positions with a neural network (`src/network.rs`).
5. The best move is printed as `bestmove`.

```mermaid
flowchart TD
    go["go: a position and a clock"] --> book{"In the book, if there is one?"}
    book -- yes --> play["bestmove"]
    book -- no --> deepen["Search one move deeper than before"]
    deepen --> order["Order the moves, best guess first"]
    order --> look["Search each move: skip or shorten the unlikely ones"]
    look --> quiet["At the end of a line: play out the captures"]
    quiet --> net["Score the position with the network"]
    net --> time{"Time left, and is it worth it?"}
    time -- yes --> deepen
    time -- no --> play
    table[("Transposition table")] <--> look
```

The board (`src/position.rs`) and the legal move generator (`src/movegen.rs`) use
bitboards: 64-bit integers with one bit per square. The engine needs no other
libraries; [cozy-chess](https://crates.io/crates/cozy-chess) is only used to test
them.

## One position, step by step

After 1.e4 e5 2.Bc4 Nc6 3.Qf3, White threatens mate with Qxf7. This is what Stormefish
prints for Black (some depths left out):

| Depth | Score | Positions | Time | Expected line |
| ---: | ---: | ---: | ---: | --- |
| 1 | +0.73 | 73 | 0 ms | Nf6 |
| 4 | +0.49 | 1,119 | 1 ms | Nf6 Qb3 d5 exd5 |
| 8 | +0.49 | 10,503 | 20 ms | Nf6 Ne2 Na5 Bd3 c6 c4 d6 Nbc3 |
| 11 | +0.47 | 35,413 | 47 ms | Nf6 Ne2 Na5 Bd3 c6 c4 d5 cxd5 cxd5 exd5 Qxd5 |
| 14 | +0.56 | 223,678 | 170 ms | Nf6 Ne2 Na5 Bd3 d5 Nbc3 d4 Nd5 Nxd5 exd5 c6 dxc6 Nxc6 O-O |

- **Iterative deepening:** it searches depth 1, then 2, and so on. Each round is quick
  compared with the next, and tells it which move to try first in that one.
- **Alpha-beta:** once 3...Nf6 is known to be good, a move like 3...a6 needs very little
  work. The first answer that refutes it, 4.Qxf7 mate, is enough. The other answers are
  never looked at.
- **Few positions:** with about 30 moves in each position, all lines of 14 moves would be
  far more than a trillion times as many. Nearly all are skipped or cut short.
- **Time:** the best move is the same in every round. On a clock, that tells the engine
  that it can stop early.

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
| Aspiration windows | From depth 5, starts with a narrow window (`window`) around the previous score and widens it when the score falls outside. |
| Transposition table | Remembers the result and best move of positions already searched (`src/tt.rs`, below). |
| Quiescence search | At depth 0, continues with captures and queen promotions until the position is calm. When in check, it searches every move. |
| Mate scores | Counted by distance from the root, so shorter mates are preferred. Mate distance pruning skips lines that cannot beat a mate already found. |
| Draw detection | Repetition, the fifty-move rule and insufficient material. A single repetition already counts as a draw inside the search. |

**Looking deeper or shallower**

A full search of every move is far too slow. These rules spend the time where it matters.
Those that skip something can miss a good move, so a change to them has to win a match.
The names in code style are their numbers in `src/params.rs`.

| Technique | Condition | Why |
| --- | --- | --- |
| Check extension | One ply deeper when in check. | There are few answers to a check, and stopping there would hide what it leads to. |
| Singular extension | One ply deeper for the table move when, from depth 8, a search of about half the depth without it finds that every other move is worse by more than a margin (`singular`). | When only one move works, a mistake about it is costly. |
| Internal iterative reduction | One ply shallower at depth 5+ when the table has no move to try first. | Without a good first move the search is slow. A shallower search finds one for the next round. |
| Razoring | Depth 1 and 2: if the evaluation is far below alpha (`razoring` for each ply), only search captures, and stop if they do not help. | So far behind, only winning material could help. |
| Reverse futility pruning | Depth 6 or less: stop if the evaluation beats beta by a margin for each ply (`reverse_futility`), which is smaller when improving. | So far ahead, the opponent would have avoided the position. |
| Null move pruning | Depth 3+: if passing the turn still beats beta, stop. The reduction starts at about 3 plies and grows with the depth (`null_move`). Not used when the side to move has only pawns and king. | If even doing nothing is good enough, a real move is too. In pawn endings that can be false: sometimes every move makes things worse (zugzwang). |
| ProbCut | From depth 5, stop when a good capture beats beta by a margin (`PROBCUT_MARGIN` in `src/search.rs`), first in the quiescence search and then in a search 4 plies shallower. | A capture that wins that much in a shallower search nearly always does in the full one too. |
| Late move pruning | Depth 4 or less: skip quiet moves once more than a limit have been tried, which grows with depth² (`late_moves`), or half as many when not improving. | Moves are ordered best first, so the last ones are rarely good. |
| Futility pruning | Depth 5 or less: skip quiet moves when the evaluation is below alpha by a margin that grows with the depth (`futility`). | A quiet move seldom gains that much in a few plies. |
| Late move reductions | Depth 3+: quiet moves from the fourth onwards are searched shallower, by an amount that grows with ln(depth)·ln(move number), and by one ply more when not improving. | Later moves are less likely to be best. The logarithms make the reduction grow quickly at first and then slowly. A move that does better than expected is searched again at full depth, so little is lost. |
| SEE pruning | Depth 6 or less: skip moves that lose more than a margin for each ply by static exchange (`quiet_loss`, and the larger `capture_loss`). In quiescence: skip every capture that loses material. | Giving away material is rarely good. Deeper searches still look for real sacrifices. |

A position is improving when the side to move is not in check and its evaluation
is higher than at its previous turn, two plies earlier. If it was in check then,
the turn before that counts; with nothing to compare with, it counts as improving.

**Scores from the table.** The transposition table may know the position from a search that was
too shallow to end this one. If its score contradicts the evaluation (an exact score, a lower
bound above it or an upper bound below it, but not a mate score), razoring, reverse futility,
null move and futility pruning use that score instead. Improving and the correction history
below still use the evaluation.

**Correction history.** The network makes similar mistakes in positions with the same
pawns, and in positions where one side has the same other pieces. So each thread remembers
how far the result of the search was from the evaluation on average, and adds that to the
evaluation the next time. All the rules above use the corrected evaluation, unless the table
has a better score, and so does quiescence.

- There are three tables: by the pawns of both sides, by White's other pieces and by
  Black's, each on its own for either side to move. The mean of the three averages is added.
- A new result counts for (depth + 1)/64 of the averages, and at most 16/64.
- Each average is at most 100 centipawns, and the correction at most 64, so it can never
  look like a mate score.
- It learns only when the result says something about the evaluation of a quiet position:
  not in check, not when the best move is a capture or promotion, not from mate scores or
  a search without one of the moves, and not from a bound that the evaluation already
  agrees with.
- The difference is always measured from the evaluation without correction. Otherwise a
  correct correction would be forgotten again.
- It is kept from move to move, and cleared by a new game.

The idea is from [chessprogramming.org](https://www.chessprogramming.org/Static_Evaluation_Correction_History).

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

**Pondering** (off by default) is searching while the opponent thinks. The engine names the
reply that it expects, from the table, and a program that wants it to ponder sends the
position after that reply with `go ponder`.

- *Until the opponent moves* there is no time limit. The search only notes after each depth
  whether it would have stopped there. It goes on also with one legal move, since that fills
  the table for the next one, but not after finding a mate.
- *The expected move* (`ponderhit`): the search goes on, and the time spent pondering counts
  as thinking. So it answers at once if it would have stopped by then, and otherwise when it
  would have stopped without pondering. That saves time for later moves.
- *Another move* (`stop`): the search ends, and the next one starts as usual. The table keeps
  what was found.

### `src/time.rs`: time management

`Limits` holds what a `go` command asked for: depth, nodes, time per move or the
clock. `Limits::budget` turns that into a soft limit (do not start another
iteration) and a hard limit (stop immediately). It plans for 22 more moves unless
told otherwise, adds three quarters of the increment, and normally never plans
more than a quarter of the clock for one move. It also sets aside time for lag
that the increment does not cover, for 30 more moves.

On a clock, `patience` then stretches or shortens the soft limit after each iteration, by
two signs of how clear the choice is:

- **Has the best move changed?** Twice the time right after a change, falling to 0.85 times
  after four iterations with the same move.
- **How much of the search went into it?** 1.35 times the time at a share of 50%, unchanged
  at about 65%, and 0.4 times at 95%, as when taking back a queen.

The hard limit does not change, so this cannot lose a game on time.

After pondering, `ponder_deadline` moves the hard limit. The search stops when the hard limit
has passed since the search *started*, but not before `ponderhit`. So our own clock never
runs for longer than the hard limit, which already leaves out `Move Overhead`.

### `src/tt.rs`: transposition table

Remembers the result and best move of positions already searched, keyed by
Zobrist hash. New entries always replace old ones. The size is a power of two.
Shared by all threads without locks: each entry is packed into one 64-bit word
and stored next to the key XORed with that word, so an entry that two threads
wrote at once fails the key check.

### `src/network.rs`: evaluation

Scores a position in centipawns from the side to move's point of view, with a small
neural network (NNUE) in `src/network.bin`. It was trained on about 2 billion
positions from games of Leela Chess Zero, to predict a mix of Leela's score (90%) and
the result of the game (10%).

- **Inputs:** 768, one for each piece, colour and square, for each of 6 areas of the own king,
  or king buckets (`src/king_buckets.rs`). So a piece can count differently when the king is
  castled, in the middle or far forward. The board is mirrored if that king is on files e to
  h, which halves the number of areas. The network for `own-games` has no king buckets
  (`BUCKETS` is 1), only the 768 inputs.
- **Hidden layer:** 1024 values (`HIDDEN`), each the sum of the weights of the pieces on the
  board. They exist twice, as seen by White and by Black.
- **Output:** the hidden values are limited to 0 to 1 and squared (SCReLU), then
  multiplied by the output weights and added up. There are 8 sets of output weights, and
  the number of pieces on the board chooses one (2 to 5 pieces the first, 30 to 32 the
  last), so that the network can judge openings and endgames differently.

All of it uses whole numbers. A move changes few pieces, so the hidden values are
not computed again: the evaluator remembers them for each ply, compares the pieces with
those of the parent position, and adds and subtracts the weights of what changed. On
processors with AVX2, found when the program runs, it uses a version of the same code
that handles 16 numbers at a time.

When a king moves to another area, or over the middle of the board, all inputs of its side
change. To save time, the evaluator also keeps the last hidden values for each side, area and
mirroring, with their position, and updates those (known as "Finny tables"). It does the same
when no position on the plies before is close. This takes about 50 kB for each thread.

To use a network of another size, see [training/README.md](training/README.md#put-a-network-in-the-engine).

The first network, with 128 values and trained on Stormefish's own games, beat the
hand-written evaluation by 322 Elo at 5+0.05, and was also faster.
Tests check that the scores are the same as those of a slow and simple calculation.

### `src/params.rs`: the numbers of the search

The margins and limits in the search are in one list, with a column for each network,
because they depend on the scores that it gives. `examples/tune.rs` tunes them with games by
[SPSA](https://www.chessprogramming.org/SPSA) (J. C. Spall, 1992). Only a build with the
feature `tune` can change them while running; otherwise they are constants.

### `src/eval.rs`: what is left of the hand-written evaluation

Before the network, positions were scored with rules written by hand: material, pawn
structure, mobility and king safety. The search still uses the piece values from it, for
exchanges and move ordering, and the check for insufficient material. `examples/match.rs`
uses the whole evaluation to choose balanced openings.

The piece values and square tables are the published PeSTO values. The king danger
weights were fitted to Stockfish's evaluations of 223,000 positions from Lichess games.
[The overview of version 4](https://github.com/isakstorme/stormefish/blob/v4/OVERVIEW.md)
describes every term, and how the weights were found.

### `src/searched_book.rs`: positions searched in advance

- An optional opening book, off by default: the option `BookFile` names its file.
  `examples/build_book.rs` makes it from Stormefish's own searches.
- The key is the first four FEN fields. The en passant square is included only if the
  capture is legal, so the same position reached by different move orders matches.
- Every line is checked when the file is loaded: the position, whether the moves are legal,
  and the scores. If anything is wrong, the engine says so and plays without the book.
- All moves in the file are almost as good as the best one, so it picks one **at random**.
- The scores do not know the game. So if a position has been on the board before, or a move
  would repeat one, that is left to the search, which counts it as a draw.

### `src/types.rs`, `bitboard.rs`, `attacks.rs`, `position.rs`, `movegen.rs`: board and move generation

- `types.rs`: colours, pieces, squares (a1 = 0 to h8 = 63) and moves, with their
  UCI text. Castling is the king's move, e1g1, where cozy-chess uses e1h1.
- `bitboard.rs`: a set of squares as a 64-bit number.
- `attacks.rs`: the squares each piece attacks. Bishops and rooks use magic
  bitboards; the ignored test `find_magics` found the numbers. The compiler
  computes all the tables.
- `position.rs`: the pieces as bitboards by type and by colour and as a list by
  square, plus the hash, three more for the correction history (the pawns, and the
  other pieces of each colour), checking pieces and pinned pieces, all updated by
  `play`. `null_move` passes
  the turn, for null move pruning. It reads and writes
  FEN. An en passant square is only kept when a legal capture exists, so
  positions that are equal under the repetition rule have the same hash.
- `movegen.rs`: legal moves only. Checks limit where pieces may go, pins keep
  them on a line, and the king avoids attacked squares, so no move has to be
  tried out first. `status` tells whether the game is won, drawn or still going.

### `src/san.rs`: move notation

Reads and writes moves like Nf3, for PGN files and the browser board.

### `src/pgn.rs`: games

Reads the tags and moves of games from a PGN file, for `examples/build_book.rs`.

### `src/uci.rs`: UCI interface

- Reads commands from standard input: `uci`, `isready`, `ucinewgame`,
  `setoption`, `position`, `go`, `ponderhit`, `stop` and `quit`.
- The search runs on a **worker thread** and is interrupted through a shared
  atomic flag, so `stop` works while the engine is thinking.
- Every `go ponder` makes a new place where `ponderhit` writes its time once. The worker
  looks there during the search, and again before it answers. So the message can come before
  the search has started or after it has finished, and cannot reach a later search. Every
  other command that ends a search also ends pondering, and so does the end of the input.
- Options: `Hash` (table size in MB), `Threads`, `Ponder` (name the expected reply, as in
  `bestmove e2e4 ponder e7e5`; off by default), `BookFile` (the path of a book of
  searched positions) and `Move Overhead` (ms set aside for lag).
- The book is used only with a clock or a fixed time per move, not for analysis
  to a fixed depth or an infinite search. While pondering, a book move waits for the
  opponent's move, and "out of book" is only printed when the guess was right.

### `src/lib.rs`

Exposes the modules so the binaries and examples
can share them. `src/main.rs` is the engine program: it calls `uci::run`, or
`bench::run` or `perft::run` when started as `stormefish bench` or `perft`.
