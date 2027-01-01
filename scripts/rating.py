#!/usr/bin/env python3
"""Estimates Stormefish's rating on the CCRL blitz scale from matches against the
engines in scripts/opponents.txt. Used by .github/workflows/rating.yml.

  scripts/rating.py <folder> [<parts> <games in each part>]

The folder has the results of each part of the match against each opponent, either
<opponent>.<part>.txt from our match tool's --save, with Stormefish as engine A, or
<opponent>.<part>.pgn from Cute Chess. With the planned parts and games, it also says
which are missing.

The rating is the one that gives the expected score, over all games, equal to the real
score. The opponents stay at their CCRL ratings. The first interval covers luck in these
games, and the second also the margins of the opponents' ratings. Neither covers the
difference in time, openings and hardware from CCRL. A game lost by a fault, such as on
time, counts as any other loss.
"""
import math
import re
import sys
from pathlib import Path

# Ways to lose without being mated, and words that tell them in a PGN file.
FAULTS = {
    "On time": r"time forfeit|on time",
    "Illegal move": r"illegal",
    "Crash": r"disconnect|connection|abandoned|crash",
}


def expected(rating, opponent):
    return 1 / (1 + 10 ** ((opponent - rating) / 400))


def estimate(results):
    """The rating, its 95% margin, and the margin that also counts the opponents' margins.
    `results` has (opponent's rating, its margin, wins, draws, losses)."""
    score = sum(w + d / 2 for _, _, w, d, _ in results)
    if not 0 < score < sum(w + d + l for _, _, w, d, l in results):
        return None
    low, high = 0.0, 6000.0
    for _ in range(60):
        middle = (low + high) / 2
        if sum(expected(middle, r) * (w + d + l) for r, _, w, d, l in results) < score:
            low = middle
        else:
            high = middle
    variance = slope = ratings = 0.0
    for r, margin, w, d, l in results:
        n, p = w + d + l, expected(low, r)
        mean = (w + d / 2) / n
        variance += w * (1 - mean) ** 2 + d * (0.5 - mean) ** 2 + l * mean**2
        weight = n * p * (1 - p) * math.log(10) / 400
        slope += weight
        # An opponent's error moves the result by its share of the slope.
        ratings += (weight * margin) ** 2
    luck = 1.96 * math.sqrt(variance) / slope
    return low, luck, math.hypot(luck, math.sqrt(ratings) / slope)


def read_pgn(text):
    """Wins, draws and losses of Stormefish, and the faults of it and of its opponent."""
    score, faults = [0, 0, 0], ({}, {})
    for game in re.split(r"^(?=\[Event )", text, flags=re.M):
        tags = dict(re.findall(r'^\[(\w+) "(.*)"\]', game, flags=re.M))
        if tags.get("Result") not in ("1-0", "0-1", "1/2-1/2"):
            continue  # not a game, or not finished
        white, black = (tags[c].lower().startswith("stormefish") for c in ("White", "Black"))
        if white == black:
            sys.exit(f"not a game of Stormefish: {tags['White']} - {tags['Black']}")
        if tags["Result"] == "1/2-1/2":
            result = 1
        else:
            result = 0 if (tags["Result"] == "1-0") == white else 2
        score[result] += 1
        # The reason is in a tag, if the end was unusual, and in the last comment.
        ending = tags.get("Termination", "")
        comments = re.findall(r"\{([^}]*)\}", game)
        reason = ending + " " + (comments[-1] if comments else "")
        fault = next((f for f, words in FAULTS.items() if re.search(words, reason, re.I)), None)
        if not fault and ending.lower() not in ("", "normal", "adjudication"):
            fault = "Other"
        if fault:
            if result == 1:
                print(f"A draw with an unusual end: {reason}", file=sys.stderr)
            else:
                side = faults[0 if result == 2 else 1]
                side[fault] = side.get(fault, 0) + 1
    return score, faults


def read_part(file):
    """The same for a file of either kind."""
    if file.suffix == ".pgn":
        return read_pgn(file.read_text(errors="replace"))
    # Wins, draws, losses, five counts of pairs, and losses on time of both.
    numbers = [int(n) for n in file.read_text().split()]
    return numbers[:3], ({"On time": numbers[8]}, {"On time": numbers[9]})


def add(total, faults):
    for fault, n in faults.items():
        total[fault] = total.get(fault, 0) + n


def report(folder, opponents, parts=None, planned=None):
    """Prints everything. `opponents` has the lines of the list."""
    results, missing, ours, theirs = [], [], {}, []
    pgn = any(folder.glob("*.pgn"))
    print("| Opponent | CCRL blitz | Wins | Draws | Losses | Score | Rating |")
    print("| --- | ---: | ---: | ---: | ---: | ---: | ---: |")
    for line in opponents:
        if not line or line.startswith("#"):
            continue
        name, rating, margin = line.split()[:3]
        files = {f.name[len(name) + 1 : -4]: f for f in folder.glob(f"{name}.*") if f.suffix in (".txt", ".pgn")}
        total, faults = [0, 0, 0], {}
        for part in sorted(files.keys() | {str(i + 1) for i in range(parts or 0)}):
            score, (a, b) = read_part(files[part]) if part in files else ([0, 0, 0], ({}, {}))
            total = [x + y for x, y in zip(total, score)]
            add(ours, a)
            add(faults, b)
            if planned and sum(score) != planned:
                missing.append(f"{name}, part {part}: {sum(score)} of {planned} games")
        theirs.append((name, faults))
        w, d, l = total
        if not w + d + l:
            print(f"| {name} | {rating} ± {margin} | 0 | 0 | 0 | | no games |")
            continue
        results.append((int(rating), int(margin), w, d, l))
        alone = estimate(results[-1:])
        shown = f"{alone[0]:.0f} ± {alone[1]:.0f}" if alone else "n/a"
        print(f"| {name} | {rating} ± {margin} | {w} | {d} | {l} | {100 * (w + d / 2) / (w + d + l):.1f}% | {shown} |")
    print()
    overall = estimate(results)
    if overall:
        print(f"Estimated CCRL blitz rating: {overall[0]:.0f} ± {overall[1]:.0f}")
        print(f"(± {overall[2]:.0f} with the margins of the opponents' own ratings)")
    else:
        print("Estimated CCRL blitz rating: undefined, no games or won or lost everything")
    print()
    if missing:
        print("**Not all games were played.** Missing:\n")
        print("\n".join(f"- {text}" for text in missing) + "\n")
    print("Games lost by a fault, which count as losses:\n")
    columns = [*FAULTS, "Other"] if pgn else ["On time"]
    print("| Engine | " + " | ".join(columns) + " |")
    print("| --- |" + " ---: |" * len(columns))
    for name, faults in [("Stormefish", ours), *theirs]:
        print(f"| {name} | " + " | ".join(str(faults.get(c, 0)) for c in columns) + " |")


def main():
    opponents = Path(__file__).with_name("opponents.txt").read_text().splitlines()
    report(Path(sys.argv[1]), opponents, *map(int, sys.argv[2:4]))


if __name__ == "__main__":
    main()
