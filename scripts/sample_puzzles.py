#!/usr/bin/env python3
"""Picks a fixed sample of Lichess puzzles, spread evenly over difficulty.

Download lichess_db_puzzle.csv.zst from https://database.lichess.org/#puzzles, then:

    zstdcat lichess_db_puzzle.csv.zst | scripts/sample_puzzles.py > puzzles/lichess.csv

The same database always gives the same sample.
"""
import csv
import hashlib
import heapq
import sys

PER_LEVEL = 100
# Lowest rating of each level. The last one has no upper limit.
LEVELS = [0, 1000, 1200, 1400, 1600, 1800, 2000, 2200, 2400, 2600]
# Keep puzzles with a settled rating that players agree are sound.
MAX_DEVIATION = 90
MIN_POPULARITY = 90
MIN_PLAYS = 1000


def main():
    best = [[] for _ in LEVELS]  # heaps holding the lowest hashes seen so far
    eligible = [0] * len(LEVELS)
    for row in csv.DictReader(sys.stdin):
        if (
            int(row["RatingDeviation"]) > MAX_DEVIATION
            or int(row["Popularity"]) < MIN_POPULARITY
            or int(row["NbPlays"]) < MIN_PLAYS
        ):
            continue
        rating = int(row["Rating"])
        level = max(i for i, low in enumerate(LEVELS) if rating >= low)
        eligible[level] += 1
        # Choosing by hash is random but repeatable, and ignores file order.
        rank = int.from_bytes(hashlib.sha256(row["PuzzleId"].encode()).digest()[:8], "big")
        keep = [row[k] for k in ("PuzzleId", "FEN", "Moves", "Rating", "Themes")]
        item = (-rank, keep)
        if len(best[level]) < PER_LEVEL:
            heapq.heappush(best[level], item)
        else:
            heapq.heappushpop(best[level], item)

    out = csv.writer(sys.stdout, lineterminator="\n")
    out.writerow(["id", "fen", "moves", "rating", "themes"])
    for low, count, heap in zip(LEVELS, eligible, best):
        if len(heap) < PER_LEVEL:
            sys.exit(f"only {len(heap)} suitable puzzles from rating {low}")
        print(f"from {low}: {count} suitable, kept {len(heap)}", file=sys.stderr)
        out.writerows(sorted((keep for _, keep in heap), key=lambda k: (int(k[3]), k[0])))


if __name__ == "__main__":
    main()
