# Experiments

Every change tried on the way to `main-candidate`, also those that failed. The forecast
is written before the match. Matches are at 5+0.05 against the branch's base, unless
noted; Elo is with its 95% interval. SPRT asked [0, 10] up to and including continuation
history, and [0, 5] after that, because two gains in a row landed around 6.

| Date | Change (branch) | Forecast | Result | Decision |
|---|---|---|---|---|
| 2026-12-27 | Think longer when the best move changes (`time-management`) | - | +6 (+1 to +10), 8,000 games, undecided | Tested further together with the next |
| 2026-12-27 | The same, and stop early when one move is clear (`stop-when-clear`) | more than +6 | +6 (+1 to +10), 8,000 games, undecided (LLR 1.07) | Stopped: probably a small gain, kept on its branch |
| 2026-12-27 | Continuation history for ordering quiet moves (`continuation-history`); bench 6.38M to 5.01M nodes | +10 to +30 | running | |
| 2026-12-27 | Search less when the position is not improving (`improving`); bench 6.38M to 4.11M nodes | +10 to +30 | not played yet | |
