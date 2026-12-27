# Training a neural network

Stormefish plays itself, and a small network learns to predict the score of the
search and the result of the game. The engine
uses the network in `src/network.bin`.

| File | Purpose |
|---|---|
| `make_data.sh` | Makes the training data with `examples/selfplay.rs` |
| `train.ipynb` | Notebook for Kaggle that runs `train.sh` |
| `train.sh` | Builds the trainer, trains a network of the chosen size, and measures the error |
| `trainer/` | The network and the settings that stay the same (`src/main.rs`), using [bullet](https://github.com/jw1912/bullet) |

The trainer is a separate program, so the engine does not depend on its libraries.
bullet is MIT, but it brings in `sfbinpack` (GPL-3.0) and `montyformat` (AGPL-3.0),
readers for data we do not use. So build the trainer yourself, and do not publish the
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

The notebook runs one of these, with 128, 256 or 512 hidden values:

```
HIDDEN=128 training/train.sh second /kaggle/working 30 games-seed*.bin
HIDDEN=256 training/train.sh second /kaggle/working 30 games-seed*.bin
HIDDEN=512 training/train.sh second /kaggle/working 30 games-seed*.bin
```

`second` is the name, and 30 the number of superbatches, of about 100 million positions
each. Without `HIDDEN`, the size is 128. The learning rate falls from `FIRST_RATE` (0.001)
to `LAST_RATE` (0.00001), which are set in the same way.

The size becomes part of the name: the network of the second command is
`/kaggle/working/second-256/second-256.bin`. The script stops if that folder, or a
checkpoint with that name, already exists.

## Put a network in the engine

1. Copy the file, such as `second-256.bin`, to `src/network.bin`.
2. Set `HIDDEN` in `src/network.rs` to its size. If they do not fit, the engine does not
   compile, and says so.
3. Replace the scores in the test `known_scores` in `src/network.rs` with those that
   `train.sh` printed at the end. This also prints them, without a graphics card:

   ```
   cargo run --release --manifest-path training/trainer/Cargo.toml -- scores src/network.bin
   ```
4. Run `cargo test --release --locked`. It checks that no number can overflow with the
   weights of this network.
5. Write the network in the log below, and its size in `README.md` and `OVERVIEW.md`.

A larger network makes the engine slower, so a lower error does not mean that it plays
better. On a laptop, compared with 128, the engine searched about 2 to 6% fewer positions
per second with 256, and about 20% fewer with 512.

## The network

(768 -> 128)x2 -> 1 with SCReLU, or with 256 or 512 instead of 128: 768 inputs (own pieces, then the other side's; pawn
to king; a1 to h8), seen from both sides, with the board turned for Black. The side
to move comes first. `trainer/src/network.rs` shows how to read `quantised.bin` and
compute the score.

One game in 100 is kept apart. `trainer evaluate` compares the error on those with
the error on positions trained on: if the first is clearly larger, the network
remembers its positions instead of learning from them, and needs more data. Only a
match shows whether a network plays better.

## Log

Every network that was tried. The files are in the `networks` release on GitHub. Data: seeds, positions and the commit that made them.

| Name | Date | Data | Settings (commit) | Error, trained / other games | Match |
|---|---|---|---|---|---|
| first | 2026-12-27 | Seeds 2 and 3, 18 million positions each, `4acb816` | 128 hidden neurons, 30% result, 30 superbatches (`768d911`) | 0.00845 / 0.00893 | +322 Elo at 5+0.05 against the hand-written evaluation |
| olddata-256 | 2026-12-27 | The same as first | 256 hidden neurons, otherwise the same (`3265d56`), 6 minutes | 0.00799 / 0.00892 | Not played: no better than 128 on other games, so it needs more positions |
| olddata-512 | 2026-12-27 | The same as first | 512 hidden neurons, otherwise the same (`3265d56`), 12 minutes | 0.00741 / 0.00922 | Not played: worse than 128 on other games, it remembers its positions |
