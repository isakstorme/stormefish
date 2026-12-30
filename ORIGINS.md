# Where Stormefish comes from

What in this project is its own, what is borrowed, and what its authors have seen of other
chess engines. Written on 2026-12-29.

## In short

- The code was written for this project by AI agents (Claude), led by the owner of the
  repository. No code was knowingly copied or translated from another engine.
- The methods are mostly not new. Nearly all are published ideas that many engines use.
- Since 2026-12-23, reading the source code of other engines and move generators is
  forbidden (see [CLAUDE.md](CLAUDE.md)). **Before that, a small part of Stockfish's code and
  parts of the library cozy-chess were read.** The details are below.

## Source code that was read

Found on 2026-12-29 by searching the saved logs of the work.

| When | What | Why |
|---|---|---|
| 2026-12-16 to 12-23 | Parts of [cozy-chess](https://crates.io/crates/cozy-chess) (MIT licence) | Stormefish used this library for its moves until version 3 |
| 2026-12-21 | [Stockfish](https://github.com/official-stockfish/Stockfish) (GPL-3.0): about 28 lines of `position.cpp`, on en passant | To answer a question about draws by repetition |
| 2026-12-22 | Stockfish: selected lines, mostly declarations, of its files for the board, attacks and move generation | To answer a question about how engines divide their code into files |

Stormefish's own board and move generator (`src/bitboard.rs`, `src/attacks.rs`,
`src/position.rs`, `src/movegen.rs`) were written on 2026-12-22, after this and in the same
session. They are still in use. What they have in common with the code above, as far as we
know:

- The names and use of the types follow cozy-chess on purpose, so that they could replace it.
- En passant counts in a position only when the capture is legal. Stockfish does the same,
  and that is where the idea came from.
- The division into files is close to Stockfish's.
- For bishops and rooks, Stormefish uses classic magic bitboards with its own numbers, which
  is another method than the one seen in Stockfish.

On 2026-12-23 the code was compared automatically with the lines that had been read. Against
Stockfish, one standard number was the same. Against cozy-chess, the matches that were looked
at were test positions, function names and ordinary Rust. This is no proof: such a comparison
does not find a translation from another language.

AI models have also learned from public code, probably including chess engines. So we cannot
rule out that some parts resemble code that nobody here looked at.

If you recognise code of yours, please open an issue.

## Ideas, numbers and data from others

| What | Source |
|---|---|
| Search methods | Published ideas, many of them described on [chessprogramming.org](https://www.chessprogramming.org/). [OVERVIEW.md](OVERVIEW.md) explains them |
| Design of the network and way of working | Much follows the documentation of [Trinity](https://github.com/ayman803/trinity) |
| Normal network | Trained here, on games and scores of [Leela Chess Zero](https://lczero.org/), so much of its knowledge comes from Leela |
| `own-games` network | Trained here, only on games that Stormefish played against itself. The first of them were played with the evaluation below |
| Evaluation before the networks | Tables of numbers from PeSTO by Ronald Friederich, and weights for king safety fitted to Stockfish's scores. Only a test tool still uses it |
| Training program | Uses [bullet](https://github.com/jw1912/bullet). It is not part of the engine |

Licences and links are in the [credits](README.md#credits) and in
[training/README.md](training/README.md).

## History

| Date | Version | |
|---|---|---|
| 2026-12-17 | v1 | First version, on top of cozy-chess |
| 2026-12-21 | v2 | |
| 2026-12-22 | | Own board and move generator |
| 2026-12-23 | v3 | cozy-chess is no longer in the engine. The rule against reading other engines' code |
| 2026-12-27 | v4 | First neural network, trained on Stormefish's own games |
| 2026-12-28 | v4.2 | Network trained on Leela's games; the other remains as the option `own-games` |
| 2026-12-29 | v4.4 | |
| 2026-12-30 | v4.5 | |
