# Training a neural network

Stormefish plays itself, and a small network learns to predict the score of the
search and the result of the game. The engine
uses the network in `src/network.bin`.

| File | Purpose |
|---|---|
| `make_data.sh` | Makes the training data with `examples/selfplay.rs` |
| `train.ipynb` | Notebook for Kaggle that runs `train.sh` |
| `train.sh` | Builds the trainer, trains, and measures the error |
| `trainer/` | The network and all settings (`src/main.rs`), using [bullet](https://github.com/jw1912/bullet) |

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
2. **Training:** import `train.ipynb` in a new notebook and follow its first cell.

## The network

(768 -> 128)x2 -> 1 with SCReLU: 768 inputs (own pieces, then the other side's; pawn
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
