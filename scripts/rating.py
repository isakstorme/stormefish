#!/usr/bin/env python3
"""Estimates Stormefish's rating on the CCRL blitz scale from matches against the
engines in scripts/opponents.txt. Used by .github/workflows/rating.yml.

  scripts/rating.py <folder>

The folder has files from the match tool's --save, named <opponent>.<part>.txt, with
Stormefish as engine A. The rating is the one that gives the expected score, over all
games, equal to the real score. The interval covers luck in these games, but not errors
in the opponents' ratings or the difference in time and hardware from CCRL.
"""
import math
import sys
from pathlib import Path


def expected(rating, opponent):
    return 1 / (1 + 10 ** ((opponent - rating) / 400))


def estimate(results):
    """The rating and its 95% margin. `results` has (opponent's rating, wins, draws, losses)."""
    score = sum(w + d / 2 for _, w, d, _ in results)
    if not 0 < score < sum(w + d + l for _, w, d, l in results):
        return None
    low, high = 0.0, 6000.0
    for _ in range(60):
        middle = (low + high) / 2
        if sum(expected(middle, r) * (w + d + l) for r, w, d, l in results) < score:
            low = middle
        else:
            high = middle
    variance = slope = 0.0
    for r, w, d, l in results:
        n, p = w + d + l, expected(low, r)
        mean = (w + d / 2) / n
        variance += w * (1 - mean) ** 2 + d * (0.5 - mean) ** 2 + l * mean**2
        slope += n * p * (1 - p) * math.log(10) / 400
    return low, 1.96 * math.sqrt(variance) / slope


def main():
    folder = Path(sys.argv[1])
    lines = Path(__file__).with_name("opponents.txt").read_text().splitlines()
    results, late = [], [0, 0]
    print("| Opponent | CCRL blitz | Wins | Draws | Losses | Score | Rating |")
    print("| --- | ---: | ---: | ---: | ---: | ---: | ---: |")
    for line in lines:
        if not line or line.startswith("#"):
            continue
        name, rating = line.split()[0], int(line.split()[1])
        # Wins, draws, losses, five counts of pairs, and losses on time of both.
        parts = [[int(n) for n in f.read_text().split()] for f in folder.glob(f"{name}.*.txt")]
        if not parts:
            sys.exit(f"no results against {name}")
        total = [sum(column) for column in zip(*parts)]
        w, d, l = total[:3]
        late = [late[0] + total[8], late[1] + total[9]]
        results.append((rating, w, d, l))
        alone = estimate(results[-1:])
        shown = f"{alone[0]:.0f}" if alone else "n/a"
        print(f"| {name} | {rating} | {w} | {d} | {l} | {100 * (w + d / 2) / (w + d + l):.1f}% | {shown} |")
    overall = estimate(results)
    print()
    if overall:
        print(f"Estimated CCRL blitz rating: {overall[0]:.0f} ± {overall[1]:.0f}")
    else:
        print("Estimated CCRL blitz rating: undefined, won or lost everything")
    print(f"Lost on time: Stormefish {late[0]}, opponents {late[1]}")


if __name__ == "__main__":
    main()
