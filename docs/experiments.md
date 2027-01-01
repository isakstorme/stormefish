# Experiments

Every change tried on the way to `main-candidate`, also those that failed. The forecast
is written before the match. Matches are at 5+0.05 against the branch's base, unless
noted; Elo is with its 95% interval. SPRT asked [0, 10] up to and including continuation
history, and [0, 5] after that, because two gains in a row landed around 6. A full test
plays at most 8,000 games (`--games 8000`) since 2027-01-01, the user's decision: with 4,032,
even a real gain of 5 Elo often ended undecided.

## Releases

Small releases, often. When the winners in `main-candidate` add up to about 15 Elo since the
last version, or a new network wins:

1. Play `main-candidate` against the last version at 20+0.2 with `--sprt 0 5`; it must win.
2. Set the version, on a branch such as `release-v4.2`, and play the rating match with Cute
   Chess at 2 minutes + 1 second: 1,008 games against eight engines (`-f mode=cutechess
   -f games=125 -f time=120+1`, see the README). The user's decision on 2027-01-01. With the
   match above it takes about 53 of the day's 60 computer hours, so play nothing else that
   day. These ratings cannot be compared with those up to v4.5's 3643, which came from
   weaker opponents and shorter games.
3. Record both results, and open a pull request to `main`. The user merges, and then the
   tag is made and `main-candidate` moves onto the new `main`.

## Next

**Planned for 2027-01-02, the user's wish:** the same rating match as on 2027-01-01 (Cute Chess,
2 minutes + 1 second, 576 games against the same 8 engines, about 29 computer hours), but with
the network trained only on Stormefish's own games: v4.5 built with `own-games`. First, the
mode `cutechess` of `.github/workflows/rating.yml` needs a choice for
that build. Write the forecast before it starts. It was 189 Elo weaker than the normal build on
2026-12-30, before v4.5, so several of these opponents may be too strong for a good estimate:
look at that first. Leave the rest of the day's hours for the attack network.

Largest possible gain first:

1. The network trained on Leela's games: longer training, less weight on the result, output
   layers chosen by the number of pieces, then the position of the king
2. A better `own-games` network, from all own positions (seeds 2 to 7)
3. The numbers in the search, chosen again for the network: margins and reductions
4. Smaller: unused time in games without increment, and the transposition table

## Results

| Date | Change (branch) | Forecast | Result | Decision |
|---|---|---|---|---|
| 2026-12-27 | Think longer when the best move changes (`time-management`) | - | +6 (+1 to +10), 8,000 games, undecided | Tested further together with the next |
| 2026-12-27 | The same, and stop early when one move is clear (`stop-when-clear`) | more than +6 | +6 (+1 to +10), 8,000 games, undecided (LLR 1.07) | Stopped: probably a small gain, kept on its branch |
| 2026-12-27 | Continuation history for ordering quiet moves (`continuation-history`); bench 6.38M to 5.01M nodes | +10 to +30 | +5 (+1 to +9), 12,096 games, undecided (LLR -0.09) | Stopped: tested again with the next |
| 2026-12-27 | Search less when the position is not improving (`improving-2`, on the winners above); bench 5.01M to 4.08M nodes | +10 to +30 | Quick test: +26 (+12 to +40), 1,008 games. **Full test: +17 (+9 to +26)**, 2,016 games, won (LLR 4.04) | Merged |
| 2026-12-27 | Both time management changes and continuation history (`history-and-time`): each measured a small gain above zero | +5 to +15 | **+17 (+11 to +23)**, 4,032 games, won (LLR 7.30) | Merged |
| 2026-12-27 | Singular extensions (`singular-extensions`); bench 5.01M to 9.64M nodes, 41% of the tested moves count as singular | -10 to +15 | Quick test: -4 (-19 to +10), 1,008 games, lost | Left out |
| 2026-12-27 | The same, stricter: 80 centipawns better than the others instead of 40 (`singular-extensions-3`) | -5 to +15 | Quick test: +2 (-12 to +15), 1,008 games, lost | Left out for now. Above 0, so it should still get a full test |
| 2026-12-27 | Faster search with the same nodes (`faster-search-2`): no allocations, prefetching, less work in the network; 38% more nodes per second on the laptop | +20 to +35 | **Quick test: +68 (+55 to +82)**, 1,008 games, won (LLR 34.34). No full test needed: the same nodes | Merged |
| 2026-12-27 | All of `main-candidate` against `v4` at **20+0.2**, for the release of v4.1. The user allowed more than 100 computer hours on this day | +40 to +80 | **+73 (+62 to +85)**, 1,008 games, won (LLR 10.26), no losses on time | Release |
| 2026-12-27 | Full test of the stricter singular extensions, on top of v4.1 (`singular-extensions-4`), at most 8,000 games; bench 4.08M to 5.53M nodes. The user allowed more than 100 computer hours on this day | -5 to +10 | **+6 (+2 to +10)**, 8,028 games, won (LLR 3.94), no losses on time | Merged |
| 2026-12-27 | Correct the evaluation by how wrong it was before with the same pawns (`correction-history`); bench 5.53M to 5.72M nodes | +3 to +15 | Quick test: +10 (-3 to +23), 1,008 games. **Full test: +19 (+11 to +27)**, 2,016 games, won (LLR 4.60) | Merged. Next to try: more weight for new results, and a limit of 100 centipawns |
| 2026-12-28 | Network with 256 hidden values, trained on about 2 billion positions from Leela's games, scores scaled by 190 (`leela-256`); 6.11M nodes | +40 to +120 | **Quick test: +175 (+157 to +194)**, 1,008 games | Not used: 512 is stronger |
| 2026-12-28 | The same with 512 hidden values (`leela-512`): lower error, but fewer positions per second; 5.59M nodes | +50 to +140 | **Quick test: +226 (+207 to +247)**, 1,008 games. **Full test: +226 (+208 to +245)**, 1,008 games, won (LLR 24.57). Against `leela-256` at 5+0.05: +35 (+22 to +48), 1,008 games, won | Merged, with the build option `own-games` for the network before |
| 2026-12-28 | The same 512 network trained for 120 superbatches instead of 30 (`leela-long`), against the shorter one | +10 to +30 | Error 0.01958 against 0.01994. Quick test: +18 (+9 to +28), 2,016 games. **Full test: +31 (+19 to +43)**, 1,008 games, won (LLR 3.95) | Merged |
| 2026-12-28 | `release-v4.2` against `v4.1` at **20+0.2**, for the release: the network trained on Leela's games, correction history and singular extensions | +180 to +270 | **+252 (+234 to +272)**, 1,008 games, won (LLR 32.94), no losses on time. Rated 3512 ± 14 (v4.1: 3339 ± 21) | Release |
| 2026-12-28 | `own-games` networks with 128, 256 and 512 hidden values, trained on all own positions (seeds 2 to 5, about 72 million; 4 and 5 were played by v4), against the present `own-games` network | +10 to +50 for the best | Error 0.00976, 0.00964 and 0.00970. **Quick test of 256: +115 (+99 to +131)**, 1,008 games (`own-games-256`). **Full test: +110 (+96 to +126)**, 1,008 games, won (LLR 12.02) | Merged. More positions helped much more than the small change in error suggested |
| 2026-12-28 | Plan for 22 more moves instead of 30, to use more of the clock (`use-more-time`); no quick test, which cannot measure it | 0 to +10 | **+9 (+4 to +15)**, 4,032 games, won (LLR 5.43), no losses on time | Merged. It says nothing about games without an increment, where a very long game now runs low about 10% sooner |
| 2026-12-28 | `leela-long` with 10% instead of 30% weight on the game's result (`leela-result10`), against `leela-long` | -5 to +15 | Trained. Quick test: +2 (-12 to +15), 1,008 games. **Full test: +5 (+1 to +9)**, 8,064 games, won (LLR 3.76) | Not merged: the network with 1024 hidden values is stronger. Use 10% for the next networks |
| 2026-12-28 | `leela-long` with 1024 instead of 512 hidden values, against `leela-long`: more accurate, but slower | -10 to +30 | Trained: error 0.01849 against 0.01958, and about 5% to 20% slower on the laptop. Quick test: +27 (+13 to +40), 1,008 games. **Full test: +42 (+30 to +54)**, 1,008 games, won (LLR 5.43) | Merged. The largest possible sum in `output` was 11% over the limit of an i32, so the two sides are now added up as i64 |
| 2026-12-28 | 8 outputs chosen by the number of pieces (`output-buckets`), with new networks for both builds | +5 to +25 | Written and merged with the present networks, whose one output is copied 8 times (same nodes). Trained with 512 hidden values: error 0.01939 against 0.01958. **Quick test: +25 (+12 to +38)**, 1,008 games (`leela-buckets` against `outputs-base`, forecast 0 to +15) | Use 8 outputs for the next networks. No full test: the network with 1024 hidden values is stronger, and the one with everything gets its own |
| 2026-12-28 | The normal build against the `own-games` build, only to know the difference | +120 to +220 | **+167 (+151 to +184)**, 1,008 games | Only for information |
| 2026-12-28 | Correction history also by the pieces other than pawns of each side, and learning faster (`correction-history-2`, first commit) | +3 to +12 | Quick test: +10 (-3 to +23), 1,008 games. **Full test: +9 (+3 to +14)**, 4,032 games, won (LLR 4.30) | Merged. A table by only the last move was dropped before a match: it made balanced positions worse |
| 2026-12-28 | Correction history also by the last two moves (`correction-history-2`, second commit), against the first commit | -3 to +6 | Quick test: -14 (-27 to -1), 1,008 games | Dropped. It made the evaluation slightly more accurate, but cost 2.6% more instructions and needed 13% more nodes in the bench |
| 2026-12-28 | The search changes with the `own-games` network: 5d443c7 against 2e256f9, so mainly the better correction history | +3 to +15 | **+12 (+4 to +20)**, 2,016 games, won (LLR 3.08) | It helps this build too. With Leela's network it was +9 (+3 to +14) |
| 2026-12-28 | Capture history (`capture-history`): order captures also by how well the same capture did before | +2 to +8 | Quick test: -2 (-15 to +11), 1,008 games | Dropped, as the rule says for results below 0; a gain of a few Elo is still possible. Not played: other weights than 1/4 (differences in nodes close to noise), and leaving it out of the quiescence search (more nodes) |
| 2026-12-28 | Multi-cut (`multi-cut`, 3e18fac): stop when the singular search shows that other moves beat beta too | 0 to +6 | Quick test: +15 (+6 to +24), 2,016 games. **Full test: -7 (-14 to +1)**, 2,016 games, lost (LLR -3.45) | Dropped. It helped at 50 ms per move, but not with a clock |
| 2026-12-28 | Extend by two plies when the table move is better by far (`multi-cut`, 81ec5ef), against the commit before | 0 to +6 | Quick test: +1 (-11 to +13), 1,008 games | Dropped with multi-cut, which it builds on. Not played: margins without the extra 80 (24% more nodes) and with 160 extra; limits of 8 and 100 a line instead of 4 (nearly the same nodes) |
| 2026-12-28 | Pondering (`pondering`): on against off, only for the bot; off by default, and then the same nodes | +20 to +60 | Not played as a match. In 20 fast local games 69% of the guesses were right, with no losses on time | Merged, and on for the bot. The time budget does not use the saved time yet |
| 2026-12-28 | One network with all that won: 1024 hidden values, 10% weight on the result, and trained with 8 outputs (`leela-r10-b8`), against `leela-1024` | +5 to +25 | Trained: error 0.01823 against 0.01849. Quick test: +28 (+15 to +41), 1,008 games. **Full test: +16 (+8 to +23)**, 2,016 games, won (LLR 4.01) | Merged |
| 2026-12-28 | Release match of v4.3: `main-candidate` (289ab58) against v4.2 at 20+0.2 | +60 to +110 | **+62 (+51 to +73)**, 1,008 games, no losses on time | Less than the changes added up (+91) |
| 2026-12-28 | The same for the `own-games` build, at 5+0.05 | +100 to +150 | **+138 (+123 to +153)**, 1,008 games, no losses on time | |
| 2026-12-28 | The same with v4.2's `own-games` network on both sides, to compare the search (`own-search-check`) | +10 to +30 | **+26 (+18 to +35)**, 2,016 games, no losses on time | The code changes help this build too |
| 2026-12-28 | The input weights depend on the own king's area: 6 areas, mirrored (`leela-kings`), otherwise as `leela-r10-b8`, against that network | +10 to +40 | Code merged (`king-buckets`, same nodes). About 13% slower with this network. Quick test: +34 (+21 to +47), 1,008 games. **Full test: +36 (+24 to +47)**, 1,008 games, won (LLR 5.56) | Merged |
| 2026-12-28 | Use the time that pondering saves: a soft limit 1.5 times as long when `Ponder` is on (`ponder-time`). In 18 games of the bot with an increment, 67% of its clock was left at the end, against 31% without pondering. Both sides ponder, at 5+0.05, without a quick test since this is time management | 0 to +15 | **+1 (-4 to +7)**, 3,024 games, undecided (LLR -0.68), no losses on time | Not merged: undecided is not a win, and long games without increment would get short of time earlier. The unused clock costs little strength |
| 2026-12-28 | `own-games`: new networks with 8 trained outputs, from 108 million own positions (seeds 2 to 7; 6 and 7 were played by the network with 256 hidden values). 256 hidden values with 30% and with 10% weight on the result, and 512 with 30%. The best one against the present network | +15 to +45 | Quick tests, 1,008 games each: 30% weight +46 (+32 to +61), 10% weight +79 (+65 to +93). 512 not played: its error is hardly lower. **Full test of the one with 10%: +50 (+38 to +63)**, 1,008 games, won (LLR 6.42) | Merged |
| 2026-12-28 | `own-games`: the same with no weight at all on the result (256), and 512 hidden values with 10%. Each against the network with 256 and 10% | -20 to +15 for no weight, -15 to +20 for 512 | No weight: **-26 (-39 to -13)** in the quick test, 1,008 games. 512, about 20% slower: **+20 (+6 to +34)** in the quick test, 1,008 games; **+21 (+13 to +29)** at 5+0.05, 2,016 games, won (LLR 5.34), no losses on time (forecast +10 to +25) | 512: in the `own-games` build. No weight: dropped. So a little weight on the result helps with own positions |
| 2026-12-29 | Release match of v4.4: `release-v4.4` against v4.3 at 20+0.2. New: a network with 8 trained outputs, less weight on the result and king buckets | +30 to +55 | **+37 (+27 to +46)**, 1,008 games, no losses on time | Less than the changes added up (+52): 79% draws |
| 2026-12-29 | Rating of v4.4 on the CCRL scale (v4.3: 3568) | 3590 to 3620 | **3609 ± 13**, 1,020 games | |
| 2026-12-29 | Release match of v4.4 built with `own-games`, against v4.3 at 5+0.05 | +35 to +60 | **+75 (+62 to +88)**, 1,008 games, no losses on time | The same change as the full test of its network (+50), so the gain is probably between the two |
| 2026-12-29 | Openings in which one side is 0.8 to 1.2 pawns better (`unbalanced-openings`), to need fewer games. The matches of the king buckets (`96dfe2b` against the commit before) and of the 8 outputs (`82c3754` against the commit before) again at 5+0.05, with the new list. Compared: how many standard errors the gain is above 0, for the same number of games. With balanced openings, counted in pairs: 6.5 after 1,008 games and 3.9 after 2,016, both with 72% draws | 45 to 60% draws, and 10 to 40% more standard errors | 51 and 52% draws. King buckets +42 (+27 to +57), **6.8** standard errors; 8 outputs +13 (+2 to +23), **3.0**. Each of these numbers is uncertain by about 1 | Not merged: no sign that fewer games are needed, so the balanced list stays. The new list is kept on its branch |
| 2026-12-29 | The same network as in v4.4, trained on newer Leela games with scores by a stronger Leela network (`leela-bt4`: 28 GB instead of 11, three times as many openings), against the one in v4.4 | +10 to +35 | Error 0.01557, against 0.01653 for the network of v4.4 on the same positions. Bench 5.58M to 4.59M nodes. **-32 (-45 to -20)** in the quick test, 1,008 games, lost | Dropped. On the older positions its error is 2.5% higher: the newer games have more even positions, and the search also meets many others |
| 2026-12-29 | Tune the 18 numbers of the search in `src/params.rs` with SPSA, for the normal network of v4.4: 12,000 pairs of games at 5+0.05 (`tuning/normal-1`), then a match against the untuned numbers (`tuned-1`) | +5 to +20 | Bench 5.58M to 4.25M nodes. The largest change: futility of captures in quiescence search from 200 to 272. **+24 (+12 to +36)** in the quick test, 1,008 games. **+18 (+9 to +28)** at 5+0.05, 1,008 games, won (LLR 3.87), no losses on time | Merged |
| 2026-12-29 | 1536 hidden values instead of 1024, trained on the same newer Leela games (`leela-bt4-1536`), against the best network with 1024 | -10 to +25: more knowledge, but slower | Error 0.01528, against 0.01557 with 1024; about 20% slower. Quick test against `leela-bt4`, which was trained on the same games: **-6 (-18 to +6)**, 1,008 games | Dropped: the knowledge only just pays for the lost speed |
| 2026-12-29 | The same network trained on the older and the newer Leela games, mixed half and half (`leela-mixed`), against the one in v4.4 | -5 to +20 | Error on the older games 0.01696, against 0.01689 for the one in v4.4; on the newer ones 0.01542 against 0.01634. **-7 (-19 to +5)** in the quick test, 1,008 games | Dropped: the newer games do not help, not even mixed with the older ones |
| 2026-12-29 | Quiescence search without futility pruning of captures (`no-capture-futility`), with the network of v4.4. The tuning moved it in this direction, and Trinity gained about 60 Elo without it | -10 to +15 | Bench 5.58M to 5.60M nodes. **+52 (+40 to +64)** in the quick test, 1,008 games. On top of the tuned numbers, which had already loosened it: **+12 (+5 to +19)** at 5+0.05, 2,016 games, won (LLR 4.36), no losses on time (forecast +20 to +45) | Merged |
| 2026-12-29 | Search without razoring (`no-razoring`), with the network of v4.4. It lost 42 Elo with the evaluation of version 3; Trinity gained about 58 | -20 to +15 | Bench 5.58M to 6.07M nodes. **+19 (+10 to +27)** in the quick test, 2,016 games. Full test on top of the tuned numbers and `no-capture-futility` (forecast +8 to +20): **-16 (-26 to -7)** at 5+0.05, 1,008 games, lost | Dropped. The quick test was played without the other two changes and at a faster speed |
| 2026-12-29 | Futility pruning of quiet moves with margins twice as large (`futility-wide`: 182 + 190 for each ply). Trinity gained about 6 Elo with this | -5 to +12 | Bench 4.70M to 5.27M nodes. **-17 (-28 to -5)** in the quick test, 1,008 games, lost | Dropped |
| 2026-12-29 | Search without the reduction of a ply when the table has no move (`no-iir`) | -15 to +10 | Bench 4.70M to 9.81M nodes. **-20 (-31 to -8)** in the quick test, 1,008 games, lost | Dropped |
| 2026-12-29 | `own-games`: the removed futility pruning of captures (6d29bfb against 1810da0), which was tested only with the normal network | 0 to +40 | **+26 (+14 to +39)** in the quick test, 1,008 games | It helps this version too, so it stays removed in both |
| 2026-12-29 | The same network trained on Leela's games of August and September 2022 (`leela-2022`), 100 superbatches instead of 120 to fit in the free time, against the one in v4.4 (August only) | -10 to +12: more different games of the kind that worked, but a shorter training | Error on August 0.01694, against 0.01689 for the one in v4.4; on September 0.01720 against 0.01721. Bench 4.70M to 4.43M nodes. **+0 (-12 to +12)** in the quick test, 1,008 games. Full test: -4 (-11 to +3) at 5+0.05, 2,016 games, undecided (LLR -2.57), no losses on time | Dropped: twice as many different games do not help this network |
| 2026-12-29 | Late move reductions by the history of the move (`lmr-history`): up to two plies less or more, one for each 8,192 points | 0 to +12 | Bench 4.70M to 5.53M nodes. **+7 (-1 to +15)** in the quick test, 2,016 games. Full test: +3 (-1 to +8) at 5+0.05, 4,032 games, undecided (LLR 0.81), no losses on time | Not merged |
| 2026-12-29 | Late move reductions also for captures that lose material, half as much (`lmr-captures`) | -3 to +8 | Bench 4.70M to 4.52M nodes. **-8 (-20 to +3)** in the quick test, 1,008 games | Dropped |
| 2026-12-29 | Late move reductions: one ply more where a cutoff is expected (`lmr-cut-node`) | -3 to +12 | Bench 4.70M to 4.65M nodes. **+1 (-10 to +13)** in the quick test, 1,008 games. Full test: +1 (-4 to +5) at 5+0.05, 4,032 games, undecided (LLR -1.69), no losses on time | Not merged |
| 2026-12-30 | The normal build against the `own-games` build again, only to know the difference (+167 on 2026-12-28) | +50 to +100 | **+189 (+174 to +206)** at 5+0.05, 1,008 games, no losses on time | Only for information. The gap did not shrink, although the `own-games` version gained more in matches against its own older versions: such gains cannot be added up to compare two versions |
| 2026-12-30 | Late move reductions with a stronger effect of the history (`lmr-history-2`): up to three plies, one for each 4,096 points, against `main-candidate` | -5 to +12 | Bench 4.70M to 5.95M nodes. **-16 (-28 to -4)** in the quick test, 1,008 games | Dropped. The weaker effect was +3, undecided: leave it to a later tuning |
| 2026-12-30 | Hash table with four slots for each position (`tt-buckets`): a new entry replaces the least useful one, by depth and age, instead of always the only one | -3 to +10 with 64 MB; 0 to +20 with 4 MB, which fills up as the bot's does in long games | Bench 4.70M to 5.23M nodes, equal speed. Quick tests, 1,008 games each: 4 MB **-0 (-12 to +12)**, 64 MB **+2 (-9 to +14)**. Full test, 64 MB: **-5 (-11 to +2)** at 5+0.05, 2,016 games, lost (LLR -3.44), no losses on time | Dropped: one slot that is always replaced is simpler and not weaker |
| 2026-12-30 | A small opening book of its own: the 800 most likely positions, 30 seconds for each best move, with the network of v4.4, only for the bot | 0 to +15 | 800 positions with 1,121 moves (`lichess/own.book`). Of the 497 moves that v4.5 does not play itself in a very short search, 16 looked 25 to 67 centipawns worse than its best move in 1.5 seconds, none a blunder | The bot uses it. No match (the user's decision) |
| 2026-12-30 | ProbCut (`probcut`): stop when a good capture beats beta by 180 centipawns in a search 4 plies shallower | 0 to +10 | Bench 4.70M to 4.63M nodes. **+4 (-7 to +16)** in the quick test, 1,008 games. Full test: **+7 (+2 to +12)** at 5+0.05, 4,032 games, won (LLR 4.30), no losses on time | Merged |
| 2026-12-30 | `own-games`: ProbCut, which was tested only with the normal network | -5 to +15 | Bench 5.82M to 5.18M nodes. **+9 (-3 to +21)** in the quick test, 1,008 games | In this version too |
| 2026-12-30 | Release match of v4.5: `release-v4.5` against v4.4 at 20+0.2. New: tuned numbers, no futility pruning of captures, ProbCut (+37 added up) | +15 to +40 | **+28 (+19 to +37)**, 1,008 games, won (LLR 7.07), no losses on time | Release |
| 2026-12-30 | Rating of v4.5 on the CCRL scale (v4.4: 3609) | 3615 to 3650 | **3643 ± 13**, 1,020 games, no losses on time | More than half against all five opponents, so find stronger ones |
| 2026-12-30 | Release match of v4.5 built with `own-games`, against v4.4 at 5+0.05. New: 512 hidden values, no futility pruning of captures, ProbCut | +30 to +60 | **+32 (+20 to +44)**, 1,008 games, no losses on time | |
| 2026-12-30 | ProbCut with a margin of 120 instead of 180 (`probcut-120`): stops more often | -8 to +8 | Bench 4.63M to 4.73M nodes. **-7 (-18 to +4)** in the quick test, 1,008 games | Dropped |
| 2026-12-30 | ProbCut with a margin of 250 (`probcut-250`): stops less often | -8 to +8 | Bench 4.63M to 4.82M nodes. **-3 (-14 to +9)** in the quick test, 1,008 games | Dropped: 180 stays |
| 2026-12-30 | Search without skipping moves that lose material by static exchange (`no-exchange-pruning`), the only such rule never tested by removing it, besides reverse futility | -30 to +5 | Bench 4.63M to 5.31M nodes. **-19 (-30 to -7)** in the quick test, 1,008 games | Dropped: the rule stays |
| 2026-12-30 | After a reduced move does well, search it a ply deeper than normal if it beat the best score by more than 60 centipawns, and a ply less if by fewer than 8 (`lmr-deeper`) | -5 to +10 | Bench 4.63M to 4.96M nodes. **+0 (-11 to +12)** in the quick test, 1,008 games | Full test |
| 2026-12-30 | The same (`lmr-deeper`), full test of at most 4,032 games | -4 to +5 | **+0 (-4 to +5)**, 4,032 games, undecided (LLR -2.45) | Dropped: no gain, and simpler without |
| 2026-12-31 | No check extension (`no-check-extension`): in check, search deeper only where the search would otherwise end. Never tested before | -15 to +10 | Bench 4.63M to 3.21M nodes. **-14 (-25 to -3)** in the quick test, 1,008 games | Dropped: the extension stays |
| 2026-12-31 | Reverse futility pruning up to depth 9 instead of 6 (`reverse-futility-9`): stop earlier in positions that are far ahead | -5 to +8 | Bench 4.63M to 4.49M nodes. **+10 (-2 to +21)** in the quick test, 1,008 games | Full test |
| 2026-12-31 | The same (`reverse-futility-9`), full test of at most 4,032 games | -1 to +8 | **-2 (-6 to +3)**, 4,032 games, lost (LLR -4.00) | Dropped |
| 2026-12-31 | History pruning (`history-pruning`): up to depth 4, skip quiet moves that did badly before, by the scores that order them (below -1000 for each ply) | -5 to +12 | Bench 4.63M to 4.51M nodes. **-5 (-16 to +7)** in the quick test, 1,008 games. A first match with a limit of -4000 was stopped, since that skips almost nothing | Dropped |
| 2026-12-31 | Adaptive null move reduction (`null-move-adaptive`): search up to 3 plies less deep the further the evaluation is above beta. It lost 11 Elo with the evaluation of version 3; tried again with the network | -5 to +10 | Bench 4.63M to 4.93M nodes. **+1 (-11 to +12)** in the quick test, 1,008 games | Full test |
| 2026-12-31 | The same (`null-move-adaptive`), full test of at most 4,032 games | -4 to +5 | **+0 (-4 to +5)**, 4,032 games, undecided (LLR -2.16) | Dropped: no gain |
| 2027-01-01 | A more varied opening book for the bot, since it nearly always played the same openings (the user's wish): 1,500 positions, at most 5 moves up to 25 centipawns worse than the best (before: 800, 3 and 10), searched by v4.5 | -5 to +5 | 3,217 moves. Checked again by v4.5; 10 moves about half a pawn or more too weak were taken out | No match: only the bot uses it |
| 2027-01-01 | The same book continued to 3,500 positions, with less choice later (the user's idea): after the first 5 moves of each side at most 2 moves, up to 10 centipawns worse than the best | 0 to +5 | 6,789 moves. Checked again by v4.5: 7 of the 2,188 new moves looked about half a pawn or more too weak, and 7 of them were taken out | No match: only the bot uses it |
| 2027-01-01 | History of quiet moves also by threats (`threat-history`): separate scores by whether the other side attacks the square that the piece leaves, and the one where it goes | -3 to +12 | Bench 4.63M to 4.72M nodes. **-0 (-11 to +11)** in the quick test, 1,008 games: 140 wins and 140 losses | Full test |
| 2027-01-01 | The same (`threat-history`), full test of at most 4,032 games | -4 to +6 | **+5 (+0 to +10)**, 4,032 games, undecided (LLR 2.39 of the 2.94 it needs), no losses on time | So close that it plays at most 4,032 games more |
| 2027-01-01 | The same (`threat-history`), at most 4,032 games more. Decided before they started: it is merged only if all full test games together reach an LLR of 2.94, and dropped otherwise, without a third match | 0 to +7 for all games together | These games: +0 (-5 to +5), 4,032 games. **Together: +3 (-1 to +6)**, 8,064 games, undecided (LLR 0.24), no losses on time | Dropped, as decided before |
| 2027-01-01 | Pruning rules use the score in the table instead of the evaluation, when its bound contradicts the evaluation (`tt-eval`): razoring, reverse futility, null move and futility of quiet moves | 0 to +10 | Bench 4.63M to 4.03M nodes (`own-games`: 5.18M to 6.09M). **+9 (-2 to +21)** in the quick test, 1,008 games | Full test |
| 2027-01-01 | The same (`tt-eval`), full test of at most 4,032 games | 0 to +9 | **+0 (-4 to +5)**, 4,032 games, undecided (LLR -1.97), no losses on time | Dropped: no gain |
| 2027-01-01 | Rating of v4.5 on the CCRL blitz scale, more like CCRL's own test: played with Cute Chess at 2 minutes + 1 second, 600 games against 8 engines rated about 3520 to 3750 (before: 3643 ± 13 at 10+0.1, against five that were all weaker). The user's wish; no other matches on this day | 3600 to 3650 | **3612 ± 13** (± 14 with the margins of the opponents' ratings), 576 games: 49 wins, 432 draws, 95 losses. Stormphrax 8.0.0 34.7%, PZChessBot 8.0 36.1%, Renegade 1.3.0 35.4%, Icarus 1.0 38.9%, Superpawn 1.9.2 51.4%, Black Marlin 9.0 52.1%, akimbo 1.0.0 56.2%, Carp 3.0.1 63.2%. No losses on time, crashes or illegal moves | The new measure: compare later versions with this one, not with 3643 |
| 2027-01-02 | A network that also sees which pieces are attacked and not defended (`ATTACKS=hanging`, `leela-hanging`), otherwise trained as the one in the engine: 120 superbatches on the same games. Chosen of the three kinds because it is the fastest (about 11.5% slower) and had the lowest error in a trial of one superbatch | -10 to +30 | To be started on Kaggle in the morning | |
| 2027-01-02 | Short trainings of networks with small layers before the score (`LAYERS=8`, `LAYERS=16` and without, branch `network-layers`), 15 superbatches each, to compare the errors and how many values are zero | Error 1 to 4% lower with layers | To be started on Kaggle in the morning | |
| 2027-01-01 | Negative extension (`negative-extension`): search the table move a ply less deep when the singular search shows that it is not special and its table score beats beta, not in PV nodes | -3 to +8 | Bench 4.63M to 3.55M nodes (`own-games`: 5.18M to 5.94M); with PV nodes too 3.56M. **-1 (-13 to +10)** in the quick test, 1,008 games | Dropped, as the rule says for results below 0. Not played: only when the singular search itself reaches beta |

## Merged without a match

The bench nodes are the same, so only the speed can change.

| Date | Change | Speed |
|---|---|---|
| 2026-12-27 | Room for networks of 256 and 512 hidden values, and a faster output and update of the network | 128: +5% (uncertain, 1.8% fewer instructions). Against the old 128: 256 the same, 512 -18% |
| 2026-12-27 | A book of positions searched in advance (`BookFile`, `examples/build_book.rs`): off by default | The same |
| 2026-12-28 | No evaluation in check in the main search (`faster-network`) | 1.0% to 1.6% fewer instructions; the time saved is too small to measure on a busy laptop |
| 2026-12-28 | Fetch table entries early on ARM too (`arm`) | +5.5% on GitHub's ARM computers, from 1.80 to 1.90 million nodes per second. Nothing changes on Intel and AMD |
| 2026-12-31 | `MultiPV` (off by default) and `searchmoves`, for analysis (`multipv`) | The same |

## Tried without a match

Dropped because they did not make the engine faster. All kept the same nodes. The computer was busy, so differences of about 1% are uncertain.

| Date | Idea | Measured |
|---|---|---|
| 2026-12-27 | Static exchange evaluation only when a capture is picked | No faster than the simpler version that was kept |
| 2026-12-27 | End the quiescence search early when no capture can reach alpha | Under 1% fewer instructions |
| 2026-12-27 | Skip the network's output when in check | 0.02% fewer instructions |
| 2026-12-27 | Add and remove the first piece in one pass in the network | 0.7% fewer instructions, not faster |
| 2026-12-27 | Test for check before playing a move, so that skipped moves are not played | 3.7% fewer instructions, not faster |
| 2026-12-27 | Keep history and killer moves in local variables | 0.8%, too little |
| 2026-12-27 | Profile-guided build (`pgo-build`) | 5.7% slower in 32 pairs of bench runs (quartiles -6.7% and -4.0%). Other training runs and compiler settings did not help |
| 2026-12-28 | Loop with an index in the network's output | Exactly the same program: the compiler already unrolled it |
| 2026-12-28 | Update the network in one pass for moves that change one or two pieces | +1.2% ±0.6 and 2% fewer instructions, but a second way through the code |
| 2026-12-28 | The network's output written by hand for ARM (NEON) | -0.2%: the compiler does it as well. A native build on ARM: +0.3% |
| 2026-12-28 | Keep the evaluation in the transposition table | -3.8% ±0.9 |
| 2026-12-28 | Fetch the table entry before playing the move | -0.6% ±1.3 |
| 2026-12-28 | Fetch the weights early: when a move is played, during the update, or for the other side | Between -6.4% and +0.7% |
| 2026-12-28 | Align the weights to 1024 bytes | +0.3% ±1.1 and +1.4% ±2.3 |
| 2026-12-28 | Look up attacks of bishops, rooks and queens only if one is on the line | -2.4% ±2.1 |
