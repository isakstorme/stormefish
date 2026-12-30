# Strength over time

Newest last. Unless a section says otherwise, results are from `scripts/gauntlet.sh --record`, and ratings are on Stockfish's UCI_Elo scale and only comparable between runs with the same settings.

## 2026-12-23, cf60abb (release-3.0.0)

100 games per level, 100 ms per move.

| Stockfish | Wins | Draws | Losses | Score | Performance |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 2000 | 95 | 1 | 4 | 95.5% | 2531 |
| 2400 | 75 | 8 | 17 | 79.0% | 2630 |
| 2800 | 18 | 17 | 65 | 26.5% | 2623 |

Overall performance: 2618 (201 / 300)

## 2026-12-27, fb919ca (release-v4)

100 games per level, 100 ms per move.

| Stockfish | Wins | Draws | Losses | Score | Performance |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 2000 | 98 | 0 | 2 | 98.0% | 2676 |
| 2400 | 80 | 7 | 13 | 83.5% | 2682 |
| 2800 | 32 | 18 | 50 | 41.0% | 2737 |

Overall performance: 2716 (222.5 / 300)

## 2026-12-27, v4, CCRL scale

From `.github/workflows/rating.yml`, 200 games against each engine at 10+0.1, 1 thread.
CCRL plays at 2 minutes + 1 second, so this is an estimate. It cannot be compared with
the ratings above.

| Opponent | CCRL blitz | Wins | Draws | Losses | Score | Rating |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| velvet-1.0.0 | 2512 | 192 | 8 | 0 | 98.0% | 3188 |
| inanis-1.0.1 | 2685 | 172 | 25 | 3 | 92.2% | 3115 |
| leorik-2.4 | 2829 | 158 | 35 | 7 | 87.8% | 3171 |
| renegade-0.12.0 | 2935 | 143 | 49 | 8 | 83.8% | 3220 |
| 4ku-4.0 | 3036 | 129 | 53 | 18 | 77.8% | 3253 |

Estimated CCRL blitz rating: 3209 ± 27

## 2026-12-27, v4, CCRL scale, stronger opponents

The same settings, with opponents closer to v4 (run 52092268089).

| Opponent | Wins | Draws | Losses | Score | Rating |
| --- | ---: | ---: | ---: | ---: | ---: |
| leorik-2.4 | 166 | 25 | 9 | 89.2% | 3197 |
| renegade-0.12.0 | 146 | 45 | 9 | 84.2% | 3226 |
| 4ku-4.0 | 118 | 66 | 16 | 75.5% | 3232 |
| simbelmyne-1.10.0 | 84 | 80 | 36 | 62.0% | 3323 |
| avalanche-2.1.0 | 22 | 68 | 110 | 28.0% | 3227 |

Estimated CCRL blitz rating: 3253 ± 20

## 2026-12-27, v4.1, CCRL scale

204 games against each engine at 10+0.1, 1 thread (run 52155627460). The opponents are the
same as for v4 above, where the estimate was 3253 ± 20.

| Opponent | CCRL blitz | Wins | Draws | Losses | Score | Rating |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| leorik-2.4 | 2829 | 189 | 13 | 2 | 95.8% | 3374 |
| renegade-0.12.0 | 2935 | 161 | 35 | 8 | 87.5% | 3273 |
| 4ku-4.0 | 3036 | 135 | 56 | 13 | 79.9% | 3276 |
| simbelmyne-1.10.0 | 3238 | 112 | 73 | 19 | 72.8% | 3409 |
| avalanche-2.1.0 | 3391 | 40 | 91 | 73 | 41.9% | 3334 |

Estimated CCRL blitz rating: 3339 ± 21

Against v4 at 20+0.2: +73 Elo (95% +62 to +85) in 1,008 games.

## 2026-12-28, v4.2, CCRL scale

204 games against each engine at 10+0.1, 1 thread (run 52193471925). The opponents are
stronger than for v4.1, because v4.2 was expected to be above most of the old ones, so the
two estimates share only one opponent.

| Opponent | CCRL blitz | Wins | Draws | Losses | Score | Rating |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| avalanche-2.1.0 | 3391 | 107 | 83 | 14 | 72.8% | 3562 |
| carp-3.0.1 | 3525 | 38 | 134 | 32 | 51.5% | 3535 |
| sirius-9.0 | 3528 | 48 | 109 | 47 | 50.2% | 3530 |
| akimbo-1.0.0 | 3569 | 12 | 111 | 81 | 33.1% | 3447 |
| blackmarlin-9.0 | 3590 | 18 | 109 | 77 | 35.5% | 3487 |

Estimated CCRL blitz rating: 3512 ± 14

Against v4.1 at 20+0.2: +252 Elo (95% +234 to +272) in 1,008 games.

## 2026-12-28, v4.3, CCRL scale

204 games against each engine at 10+0.1, 1 thread (run 52304895841), the same engines as
for v4.2.

| Opponent | CCRL blitz | Wins | Draws | Losses | Score | Rating |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| avalanche-2.1.0 | 3391 | 126 | 76 | 2 | 80.4% | 3636 |
| carp-3.0.1 | 3525 | 62 | 136 | 6 | 63.7% | 3623 |
| sirius-9.0 | 3528 | 48 | 124 | 32 | 53.9% | 3555 |
| akimbo-1.0.0 | 3569 | 24 | 133 | 47 | 44.4% | 3530 |
| blackmarlin-9.0 | 3590 | 24 | 114 | 66 | 39.7% | 3517 |

Estimated CCRL blitz rating: 3568 ± 13

Against v4.2 at 20+0.2: +62 Elo (95% +51 to +73) in 1,008 games. The build with the
network from Stormefish's own games, against that of v4.2 at 5+0.05: +138 Elo (95% +123 to
+153) in 1,008 games.

## 2026-12-29, v4.4, CCRL scale

204 games against each engine at 10+0.1, 1 thread (run 52484835222), the same engines as
for v4.3.

| Opponent | CCRL blitz | Wins | Draws | Losses | Score | Rating |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| avalanche-2.1.0 | 3391 | 144 | 57 | 3 | 84.6% | 3686 |
| carp-3.0.1 | 3525 | 75 | 118 | 11 | 65.7% | 3638 |
| sirius-9.0 | 3528 | 66 | 115 | 23 | 60.5% | 3602 |
| akimbo-1.0.0 | 3569 | 39 | 133 | 32 | 51.7% | 3581 |
| blackmarlin-9.0 | 3590 | 28 | 136 | 40 | 47.1% | 3570 |

Estimated CCRL blitz rating: 3609 ± 13

Against v4.3 at 20+0.2: +37 Elo (95% +27 to +46) in 1,008 games. The build with the
network from Stormefish's own games, against that of v4.3 at 5+0.05: +75 Elo (95% +62 to
+88) in 1,008 games.

## 2026-12-29, v4.4 against Stockfish 16 at full strength

One match on the laptop, while the bot could also play: 40 games at 10+0.1, 1 thread and
64 MB of hash each, balanced openings.

0 wins, 22 draws, 18 losses (27.5%): -168 Elo (95% -243 to -106). No losses on time.

**Not a fair match:** this Stockfish was Ubuntu's package, which is built for any PC and does
not use AVX2, so it was slower than it should be. The real difference is probably larger.

## 2026-12-29, v4.4 against Stockfish 19 at full strength

100 games on the laptop at 10+0.1, while the bot could also play: 1 thread and 64 MB of hash
each, balanced openings, each played with both colours. Stockfish was the official release
(x86-64, using AVX2 and BMI2).

0 wins, 35 draws, 65 losses (17.5%): -269 Elo (95% -333 to -218). No losses on time.

## 2026-12-29, v4.4 against Trinity 1.2.0

200 games on the laptop at 10+0.1, while the bot could also play: 1 thread and 64 MB of hash
each, balanced openings, each played with both colours. Trinity was the official release
(x86-64-v3).

8 wins, 124 draws, 68 losses (35.0%): -108 Elo (95% -137 to -80). No losses on time. The
forecast was 37 to 47%.

## 2026-12-30, v4.5, CCRL scale

204 games against each engine at 10+0.1, 1 thread (run 52737294085), the same engines as
for v4.4.

| Opponent | CCRL blitz | Wins | Draws | Losses | Score | Rating |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| avalanche-2.1.0 | 3391 | 154 | 50 | 0 | 87.7% | 3733 |
| carp-3.0.1 | 3525 | 92 | 108 | 4 | 71.6% | 3685 |
| sirius-9.0 | 3528 | 64 | 119 | 21 | 60.5% | 3602 |
| akimbo-1.0.0 | 3569 | 47 | 139 | 18 | 57.1% | 3619 |
| blackmarlin-9.0 | 3590 | 35 | 153 | 16 | 54.7% | 3622 |

Estimated CCRL blitz rating: 3643 ± 13

Against v4.4 at 20+0.2: +28 Elo (95% +19 to +37) in 1,008 games. The build with the
network from Stormefish's own games, against that of v4.4 at 5+0.05: +32 Elo (95% +20 to
+44) in 1,008 games. Every opponent scored less than half, so the next version needs
stronger ones.
