# Training a neural network

A small network learns to predict the score of a search and the result of the game. The
normal one, `src/network.bin`, learns from games of Leela Chess Zero, and
`src/network-own-games.bin` only from games that Stormefish plays against itself.

| File | Purpose |
|---|---|
| `make_data.sh` | Makes the training data with `examples/selfplay.rs` |
| `train.ipynb` | Notebook for Kaggle that runs `train.sh` |
| `train.sh` | Builds the trainer, trains a network of the chosen size, and measures the error |
| `trainer/` | The network and the settings that stay the same (`src/main.rs`), using [bullet](https://github.com/jw1912/bullet) |

The trainer is a separate program, so the engine does not depend on its libraries.
bullet is MIT, but it brings in `sfbinpack` (GPL-3.0), which reads the games of Leela, and
`montyformat` (AGPL-3.0), a reader for data we do not use. So build the trainer yourself, and do not publish the
built program as MIT.

## On Kaggle

Kaggle needs a verified phone number for internet access and GPUs.

1. **Data:** a notebook with Internet on and no accelerator. It needs one cell:

   ```
   !git clone -q --depth 1 https://github.com/isakstorme/stormefish /tmp/stormefish
   !/tmp/stormefish/training/make_data.sh 2 18000000 /kaggle/working > /kaggle/working/log.txt 2>&1
   !tail -n 25 /kaggle/working/log.txt
   ```

   Run it with Save Version, Save & Run All. 18 million positions take about 10
   hours. Use another seed (here 2) for each file.
2. **Training:** import `train.ipynb` in a new notebook and follow its first cell. It
   trains on every `games-seed*.bin` that was added as input.

The notebook runs one of these. `HIDDEN` can also be 1024, for more positions than these:

```
HIDDEN=128 training/train.sh second /kaggle/working 30 games-seed*.bin
HIDDEN=256 training/train.sh second /kaggle/working 30 games-seed*.bin
HIDDEN=512 training/train.sh second /kaggle/working 30 games-seed*.bin
```

`second` is the name, and 30 the number of superbatches, of about 100 million positions
each. Without `HIDDEN`, the size is 128. The learning rate falls from `FIRST_RATE` (0.001)
to `LAST_RATE` (0.00001), which are set in the same way.

`KING_BUCKETS=yes` trains a network with [king buckets](#the-network); without it, the network
has none. It is set in the same way, also with `leela`:

```
KING_BUCKETS=yes HIDDEN=1024 RESULT_SHARE=0.1 training/train.sh leela-kings /kaggle/working 120 leela
```

`ATTACKS=attacked`, `hanging` or `both` trains a network whose inputs also tell
[about attacks](#attacks); without it, or with `none`, they do not.

`LAYERS=8` or `16` trains a network with [small layers](#small-layers) before the score;
without it, or with `none`, it has none.

`RESULT_SHARE` is how much of the game's result the network learns; the rest is the score.
Without it, 0.3. The error is always measured with 0.3, so that it can be compared.

None of these is part of the name, so choose one that tells them. For `ATTACKS` this matters
most, because the file does not tell `attacked` and `hanging` apart.

The size becomes part of the name: the network of the second command is
`/kaggle/working/second-256/second-256.bin`. The script stops if that folder, or a
checkpoint with that name, already exists. Every new network has [8 outputs](#the-network).

## On games of Leela Chess Zero

With `leela` instead of files, `train.sh` downloads positions that Leela Chess Zero played
and that are used to train Stockfish. The network in the engine is made from them. In a
Kaggle notebook with a GPU and Internet on, without any input:

```
!git clone -q --depth 1 --branch main-candidate https://github.com/isakstorme/stormefish /tmp/stormefish
!HIDDEN=256 LEELA_GB=1 /tmp/stormefish/training/train.sh leela-trial /kaggle/working 1 leela
!HIDDEN=256 /tmp/stormefish/training/train.sh leela /kaggle/working 30 leela
```

The second line is a trial with the first GB, the third the real training. It needs about 23 GB in
`/tmp` (59 GB for `leela-bt4`, 42 GB for `leela-mixed` and about 60 GB for `leela-2022`), and nothing of the data is written to `/kaggle/working`.

- **File:** `test80-2022-08-aug-16tb7p.v6-dd.min.binpack` (10.8 GB) from
  [official-stockfish/master-binpacks](https://huggingface.co/datasets/official-stockfish/master-binpacks):
  by its name, Leela's run T80 of August 2022. For a position it stores the score, the
  result, the move and the ply. At 2.85 bytes each, that is about 3.8 billion, of which about
  2.2 billion are left after the filter, or 22 superbatches.
- **The next month too, with `leela-2022`:** also
  `test80-2022-09-sep-16tb7p.v6-dd.min.binpack.zst` (10.4 GB, compressed) from
  [linrock/test80-2022](https://huggingface.co/datasets/linrock/test80-2022), one block of each
  file in turn. That page names no licence, but it is a converted copy of Leela's training
  data, which is under the ODbL, and that licence asks for the same one on changed versions.
  The same page has the August file, which the Stockfish project's collection has under the
  ODbL. leela-kings-1024, which never saw September, has about the same error on both months.
- **Newer, with `leela-bt4`:** January to March 2024 of the same run, 28 GB, from
  [test80-bt4-relabel](https://huggingface.co/datasets/xushawn/test80-bt4-relabel) (ODbL 1.0).
  By its description, the scores were computed again with Leela's later network BT4. Measured
  on samples: about 2.3 billion positions per 10 GB after the filter, 38% of them with 26 or more pieces (12% in the older file),
  and a scale of 300 to 310, so 280 is kept for both.
- **Both, with `leela-mixed`:** the older file and the first of the newer ones, one block of each
  in turn. The network from the newer games alone was 32 Elo weaker, although its error was
  lower on them: they have more even positions, and on the older ones its error was higher.
- **Not T90 or T91:** the author of
  [this set](https://huggingface.co/datasets/adamtwiss/t91-binpacks-filtered) measured networks
  from T91 64 to 100 Elo weaker than from as many positions of T80.
- **Filter:** as for our own games (no check, capture or promotion), and no score of 100 pawns
  or more. About 11% are also marked in the file to be skipped.
- **Kept apart:** one block of 1 MB in 200, which `evaluate` uses.
- **Speed:** unpacking gave about 4 million positions a second with 4 threads on a laptop,
  so it can hold back a fast graphics card.

**Scale.** A score of 280 in this file means what 400 means in training on our own games: an
expected result of 73%. So the target is `sigmoid(score / 280)` mixed with the result (`RESULT_SHARE`). The
errors cannot be compared with those of our own games. The scores of such a network will be
larger: on the same positions with 20 pieces or more, half of Leela's are above 153 (219 on
the scale of the engine), and half of those of the network `first` above 79. The limits in
the search are in centipawns, so compare the scores before a match. `SCALE` in
`src/network.rs` can bring them back to the old size without a new training.

**Licence.** The data is under the [Open Database License
1.0](https://opendatacommons.org/licenses/odbl/1-0/), its contents under the [Database
Contents License 1.0](https://opendatacommons.org/licenses/dbcl/1-0/)
([source](https://storage.lczero.org/files/training_data/LICENSE.txt)). When a network made
from it is published, in the engine or in a release, add this to `README.md` and to the
release (not legal advice):

> The neural network was trained on positions from self-play games of
> [Leela Chess Zero](https://lczero.org/). It contains information from the
> [Leela Chess Zero training data](https://storage.lczero.org/files/training_data/), which is
> made available under the [Open Database License (ODbL)
> 1.0](https://opendatacommons.org/licenses/odbl/1-0/), as converted by the Stockfish project in
> [master-binpacks](https://huggingface.co/datasets/official-stockfish/master-binpacks).
> The scripts that select the positions are in
> [training](https://github.com/isakstorme/stormefish/tree/main/training).

With `leela-2022`, add after "master-binpacks": "and by linrock in
[test80-2022](https://huggingface.co/datasets/linrock/test80-2022)".

## Put a network in the engine

1. Copy the file, such as `second-256.bin`, to `src/network.bin`. The engine needs a
   network with 8 outputs: [convert](#the-network) an older one first. One trained only on
   Stormefish's own games goes to `src/network-own-games.bin`, for the build with
   `--features own-games`.
2. In `src/network.rs`, next to the name of the file, set `HIDDEN` to its size, `BUCKETS` to
   `crate::king_buckets::COUNT` if it was trained with king buckets and otherwise to 1,
   `ATTACKS` to the kind it was trained with (`Attacks::None` without `ATTACKS`),
   `Chosen` to `super::Direct`, or with `LAYERS` to `crate::small_layers::Layers<8, 4>` or
   `Layers<16, 8>`, and
   `SCALE` to the size its scores should have. If the size is wrong, the engine does not compile,
   and says so. 400 is the scale of the training. The normal network uses 180, because
   those trained on Leela's games give about twice the scores.
3. Replace the scores in the test `known_scores` in `src/network.rs` with those that
   this prints, without a graphics card. `none` is the kind of `ATTACKS`, and the last
   number is `SCALE`; `train.sh` prints them for 400:

   ```
   cargo run --release --manifest-path training/trainer/Cargo.toml -- scores none src/network.bin 180
   ```
4. Run `cargo test --release --locked`, also with `--features own-games`. It
   checks that no number can overflow with the weights of this network.
5. Write the network in the log below, and its size in `README.md` and `OVERVIEW.md`.

A larger network makes the engine slower, so a lower error does not mean that it plays
better. On a laptop, compared with 128, the engine searched about 2 to 6% fewer positions
per second with 256, and about 20% fewer with 512. 1024 costs up to another 20%. With 6 king
buckets, 1024 searched about 13% fewer positions per second than without.

## The network

(768 -> 128)x2 -> 8 with SCReLU, or with 256, 512 or 1024 instead of 128: 768 inputs (own pieces, then the other side's; pawn
to king; a1 to h8), seen from both sides, with the board turned for Black. The side
to move comes first. `trainer/src/network.rs` shows how to read `quantised.bin` and
compute the score.

With king buckets, there are 768 inputs for each area of the board where the own king can
stand, so (768 x 6 -> 1024)x2 -> 8 with the 6 areas in `src/king_buckets.rs`. The engine and the
trainer both use that file. If the own king is on files e to h, the board is mirrored first.
Mirroring belongs to the king buckets: a network without them sees the board as it is.

In training, each input weight is the sum of one for its area and one that all areas share, so
that the rare areas learn from the others too (a factoriser). The file has only the sums. Each
part is limited to 0.99 instead of 1.98, so the sums are not larger than without king buckets,
and the hidden values fit in an i16 with every network trained this way. A network with 1024
hidden values and 6 areas takes 9.5 MB instead of 1.6.

To try other areas, change the table in `src/king_buckets.rs` before the training. All networks
with king buckets must then be trained again, in both builds. If only the borders moved, the
size of the file does not tell, and the test `known_scores` only if a king of its positions
stands in another area now. The two tests `made_up_network` print the new scores of the made-up network, which must be equal.

Only one of the 8 outputs is used for a position, so that the network can judge openings and
endgames differently. The number of pieces on the board, with kings and pawns, chooses it:
2 to 5 pieces the first, 6 to 9 the second, and so on, and 30 to 32 the last. This is
`MaterialCount<8>` of bullet, and the engine has the same rule.

The networks in the log up to `second-512` have one output, unless it says 8 outputs. `evaluate` and `scores` can still
read them. For the engine, copy the output 8 times, which gives the same scores:

```
cargo run --release --manifest-path training/trainer/Cargo.toml -- copy-output old.bin new.bin
```

One game in 100 is kept apart. `trainer evaluate` compares the error on those with
the error on positions trained on: if the first is clearly larger, the network
remembers its positions instead of learning from them, and needs more data. Only a
match shows whether a network plays better.

### Attacks

A piece can have other weights when it is attacked or defended: then there are 768 inputs for
each state, inside each king bucket. `src/piece_states.rs` finds the states, with the engine's own
code for attacks, and the trainer includes the same files. The kinds, for `ATTACKS`:

| Kind | States | Piece in state 0 | Other states |
|---|---|---|---|
| `none` | 1 | all | |
| `attacked` | 2 | not attacked | 1: attacked |
| `hanging` | 2 | safe or defended | 1: attacked and not defended |
| `both` | 4 | neither attacked nor defended | 1: defended, 2: attacked, 3: both |

A pinned piece still attacks and defends, and nothing reaches through another piece. All states
and areas share a part of each weight in training, as described above. `evaluate` and `scores`
need the kind too, such as `trainer evaluate <folder> hanging <network.bin>`. They refuse a file
with another number of states, but cannot tell `attacked` and `hanging` apart. In the trainer,
finding the inputs of a position takes about 0.22 µs instead of 0.06 on a laptop, for one thread.

### Small layers

Without `LAYERS`, the hidden values go straight to the score. With `LAYERS=8` or `16`, there are
two small layers in between, so that the network can combine what it sees. Both sides together
have as many inputs for the first as there are hidden values on one side:

```
(768 x king buckets x states -> 1024)x2 -> 1024 products -> 8 or 16 -> 32 -> 1
```

1. The hidden values are limited to 0 to 1. Those of each side are cut in two halves, and the
   first of one half is multiplied by the first of the other, and so on.
2. A layer to 8 or 16 values, and one to 32. Each value is limited to 0 to 1 and squared.
3. A layer to the score.

There are 8 of each layer, and the number of pieces chooses one, as for the 8 outputs above. It
works with every `HIDDEN`, `KING_BUCKETS`, `ATTACKS` and `RESULT_SHARE`.

The engine skips each group of four products that are all zero, so its speed depends on how
many there are. `evaluate` and `scores` print it for such a network, for example "2.5% of the
inputs of the first small layer are not zero, and 9.7% of the groups of four". With 1024 hidden
values and made-up weights, the engine searched about 7 to 9% fewer positions per second on a
laptop with 16 values if 10% of the groups are not zero, 17% with 30%, and 21% with 50%. With 8
values: 5%, 11% and 14%.

**File.** After the hidden biases, in this order, each for the 8 outputs in turn. Lowest byte
first, and the whole file is filled up to a multiple of 64 bytes:

| Part | Type | One is | Order, for each output |
|---|---|---|---|
| Weights of the first layer | i8 | 64 | For each group of 4 inputs, for each value, the 4 weights |
| Its biases | i32 | 127 x 64 | |
| Weights of the second layer | i16 | 512 | For each 2 inputs, for each of the 32 values, the 2 weights |
| Its biases | i32 | 127 x 127 x 512 | |
| Weights of the last layer | i16 | 1024 | |
| Its bias | i32 | 15878 x 1024 | |

The inputs of the first layer are the products of the side to move, then of the other side. In
each 32, the second and third eight change places, because that is how AVX2 packs them. The
engine rounds the products down to whole numbers up to 127, and so does the training. The size
of the file tells the trainer whether a network has such layers, and the engine does not
compile with the wrong size. `src/small_layers.rs` and `trainer/src/layers.rs` compute the score.

**Sources.** Several layers, and multiplying the hidden values in pairs, are described on
[chessprogramming.org](https://www.chessprogramming.org/NNUE). Skipping zeros in groups of four
comes from the text of the
[documentation of Stockfish's trainer](https://github.com/official-stockfish/nnue-pytorch/blob/master/docs/nnue.md).
The sizes of the numbers and the code are our own.

## Log

Every network that was tried. The files are in the `networks` release on GitHub. Data: seeds, positions and the commit that made them.

| Name | Date | Data | Settings (commit) | Error, trained / other games | Match |
|---|---|---|---|---|---|
| first | 2026-12-27 | Seeds 2 and 3, 18 million positions each, `4acb816` | 128 hidden neurons, 30% result, 30 superbatches (`768d911`) | 0.00845 / 0.00893 | +322 Elo at 5+0.05 against the hand-written evaluation |
| olddata-256 | 2026-12-27 | The same as first | 256 hidden neurons, otherwise the same (`3265d56`), 6 minutes | 0.00799 / 0.00892 | Not played: no better than 128 on other games, so it needs more positions |
| olddata-512 | 2026-12-27 | The same as first | 512 hidden neurons, otherwise the same (`3265d56`), 12 minutes | 0.00741 / 0.00922 | Not played: worse than 128 on other games, it remembers its positions |
| leela-256 | 2026-12-28 | Leela, about 2 billion positions | 256 hidden neurons, 30% result, 30 superbatches (`6486aef`), 23 minutes with the download | 0.02070 / 0.02118 on Leela's positions (the network `first`: about 0.0335) | +175 Elo at 50 ms per move against the network before (`first`). Not used |
| leela-512 | 2026-12-28 | Leela, about 2 billion positions | 512 hidden neurons, otherwise the same, 25 minutes | 0.01947 / 0.01994 | +226 Elo at 5+0.05 against `first`, and +35 against leela-256. In v4.2 |
| leela-long-512 | 2026-12-28 | The same as leela-512 | 512 hidden neurons, 30% result, 120 superbatches, 90 minutes | 0.01911 / 0.01958 on Leela's positions | +31 Elo at 5+0.05 against leela-512 |
| leela-result10-512 | 2026-12-28 | The same as leela-512 | 512 hidden neurons, 10% result, 120 superbatches, 93 minutes. Scores 2% larger than those of leela-long-512 | 0.01914 / 0.01959, measured with 30% result like the others | +5 Elo at 5+0.05 against leela-long-512 |
| leela-1024 | 2026-12-28 | The same as leela-512 | 1024 hidden neurons, 30% result, 120 superbatches, 2 hours. Scores 5% larger than those of leela-long-512, so its scale is 180 | 0.01797 / 0.01849 | +42 Elo at 5+0.05 against leela-long-512. In v4.3 |
| leela-buckets-512 | 2026-12-28 | The same as leela-512 | 512 hidden neurons, 8 outputs chosen by the number of pieces, 30% result, 120 superbatches. Scores as large as those of leela-long-512 | 0.01890 / 0.01939 | +25 Elo at 50 ms per move against leela-long-512 |
| leela-r10-b8-1024 | 2026-12-28 | The same as leela-512 | `HIDDEN=1024 RESULT_SHARE=0.1`, 8 outputs, 10% result, 120 superbatches, 2 hours. Scores as large as those of leela-1024 | 0.01774 / 0.01823, measured with 30% result like the others | +16 Elo at 5+0.05 against leela-1024 |
| leela-kings-1024 | 2026-12-28 | The same as leela-512 | `KING_BUCKETS=yes HIDDEN=1024 RESULT_SHARE=0.1`, 8 outputs, 120 superbatches, 3 hours. Scores as large as those of leela-r10-b8-1024 in the bot's games, 8% larger in games at 1,000 nodes per move | 0.01668 / 0.01736, measured with 30% result | +36 Elo at 5+0.05 against leela-r10-b8-1024. In the engine |
| leela-bt4-1024 | 2026-12-29 | Leela, January to March 2024 with scores by BT4, about 6.5 billion positions | `KING_BUCKETS=yes HIDDEN=1024 RESULT_SHARE=0.1`, 8 outputs, 120 superbatches (`4ec1681`), 3 hours. Scores 13% smaller than those of leela-kings-1024 in the bot's games, so `SCALE` is 200 | 0.01556 / 0.01557, measured with 30% result. leela-kings-1024 has 0.01653 on the same positions, but is better on the older ones (0.01689, against 0.01730) | -32 Elo at 50 ms per move against leela-kings-1024: dropped |
| leela-bt4-1536 | 2026-12-29 | The same as leela-bt4-1024 | `HIDDEN=1536`, otherwise the same, 4 hours. Scores as large as those of leela-kings-1024 with a `SCALE` of 200 | 0.01521 / 0.01528, measured with 30% result. On the older positions 0.01685: 2.5% lower than leela-bt4-1024 | -6 (-18 to +6) against leela-bt4-1024 in the quick test, dropped |
| leela-mixed-1024 | 2026-12-29 | Half the games of leela-kings-1024, half those of leela-bt4-1024, in turns | `KING_BUCKETS=yes HIDDEN=1024 RESULT_SHARE=0.1`, 8 outputs, 120 superbatches (`0bf9494`), 3 hours. Scores 5% smaller than those of leela-kings-1024, so `SCALE` 189 | 0.01615 / 0.01647, measured with 30% result on the mixed positions. On the older ones 0.01696, on the newer ones 0.01542 | -7 (-19 to +5) against leela-kings-1024 in the quick test, dropped |
| leela-2022-1024 | 2026-12-30 | Leela, August and September 2022, half each | `KING_BUCKETS=yes HIDDEN=1024 RESULT_SHARE=0.1`, 8 outputs, 100 superbatches. Scores 2% smaller than those of leela-kings-1024, so `SCALE` 184 | On August 0.01694, on September 0.01720, measured with 30% result: as leela-kings-1024 (0.01689 and 0.01721) | -4 (-11 to +3) against leela-kings-1024 at 5+0.05, dropped |
| layersnone-1024, layers8-1024, layers16-1024 | 2027-01-02 | The same as leela-512 | `KING_BUCKETS=yes HIDDEN=1024 RESULT_SHARE=0.1`, 8 outputs, without `LAYERS`, with 8 and with 16, only 15 superbatches each (`3185647`, branch `network-layers`), 21, 25 and 27 minutes | 0.01818 / 0.01865, 0.01775 / 0.01821 and 0.01788 / 0.01833, measured with 30% result | Not played: a trial, see `docs/experiments.md` |
| leela-hanging-1024 | 2027-01-02 | The same as leela-512 | `ATTACKS=hanging KING_BUCKETS=yes HIDDEN=1024 RESULT_SHARE=0.1`, 8 outputs, 120 superbatches (`646a2d9`), 3 hours 14 minutes. Scores 1% smaller than those of leela-kings-1024 in the bot's games, so `SCALE` stays 180 | 0.01624 / 0.01700, measured with 30% result | -7 (-20 to +6) against leela-kings-1024 in the quick test, dropped |
| second-128 | 2026-12-28 | Own games, seeds 2 to 5, about 72 million positions. 2 and 3 as for `first`, 4 and 5 played by v4 (its network is `first`) | 128 hidden neurons, 30% result, 30 superbatches | 0.00945 / 0.00976 (other positions than for `first`) | Not played |
| second-256 | 2026-12-28 | The same as second-128 | 256 hidden neurons, otherwise the same | 0.00904 / 0.00964, the lowest of the three | +110 Elo at 5+0.05 against `first`. In v4.3, in the `own-games` build |
| second-512 | 2026-12-28 | The same as second-128 | 512 hidden neurons, otherwise the same | 0.00859 / 0.00970: it still remembers its positions | Not played |
| third-256 | 2026-12-28 | Own games, seeds 2 to 7, about 108 million positions. 6 and 7 were played by the version whose network is `second-256` | 256 hidden neurons, 8 outputs, 30% result, 30 superbatches (`01c4021`), 8 minutes. Scores 9% larger than those of second-256 | 0.00967 / 0.01002 (other positions than for `second`): it remembers its positions less than second-256 | +46 Elo at 50 ms per move against second-256 |
| third-r10-256 | 2026-12-28 | The same as third-256 | `RESULT_SHARE=0.1`, otherwise the same. Scores 1% larger than those of second-256 in the bot's games, 6% smaller in games at 1,000 nodes per move | 0.01029 / 0.01055, measured with 30% result | +50 Elo at 5+0.05 against second-256. In the `own-games` build of v4.4 |
| third-512 | 2026-12-28 | The same as third-256 | 512 hidden neurons, otherwise the same, 15 minutes | 0.00925 / 0.00998: hardly better than third-256, and slower | Not played |
| third-r0-256 | 2026-12-28 | The same as third-256 | `RESULT_SHARE=0`, otherwise the same | 0.01107 / 0.01126, measured with 30% result | -26 Elo at 50 ms per move against third-r10-256: dropped |
| third-r10-512 | 2026-12-28 | The same as third-256 | `HIDDEN=512 RESULT_SHARE=0.1`, otherwise the same, 16 minutes | 0.00992 / 0.01033, measured with 30% result: 2% lower than third-r10-256 | +21 Elo at 5+0.05 against third-r10-256, although it is about 20% slower. In the `own-games` build |
