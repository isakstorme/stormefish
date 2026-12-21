#!/usr/bin/env bash
# Plays the current build against Stockfish at several strengths and estimates
# Stormefish's rating on Stockfish's UCI_Elo scale.
#
#   scripts/gauntlet.sh [--levels "2000 2400 2800"] [--games 100] [--ms 100]
#                       [--threads N] [--record]
#
# --games is per level. --record appends the result to docs/strength.md.
# The ratings are only comparable between runs with the same settings: Stockfish
# calibrates UCI_Elo at longer time controls than these.
set -euo pipefail
cd "$(dirname "$0")/.."

levels="2000 2400 2800"
games=100
ms=100
threads=$(( $(nproc) / 2 > 0 ? $(nproc) / 2 : 1 ))
record=false
while [[ $# -gt 0 ]]; do
    case $1 in
        --levels) levels=$2; shift 2 ;;
        --games) games=$2; shift 2 ;;
        --ms) ms=$2; shift 2 ;;
        --threads) threads=$2; shift 2 ;;
        --record) record=true; shift ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
done

stockfish=$(command -v stockfish || true)
if [[ -z $stockfish ]]; then
    echo "Stockfish is not installed (on Ubuntu: sudo apt install stockfish)" >&2
    exit 1
fi

# Stockfish ignores a UCI_Elo outside its range and plays at full or lowest
# strength instead, which would make the result meaningless.
read -r elo_min elo_max < <(printf 'uci\nquit\n' | "$stockfish" |
    sed -nE 's/^option name UCI_Elo .* min ([0-9]+) max ([0-9]+).*/\1 \2/p')
for level in $levels; do
    if [[ -n ${elo_min:-} ]] && ((level < elo_min || level > elo_max)); then
        echo "Stockfish only supports levels $elo_min to $elo_max, not $level" >&2
        exit 2
    fi
done

cargo build --release --quiet --bin stormefish --example match
engine="target/release/stormefish;OwnBook=false"

echo "Gauntlet: $games games per level at $ms ms per move, $threads at a time"
results=()
for level in $levels; do
    printf '  Stockfish %-5s ' "$level"
    out=$(target/release/examples/match "$engine" \
        "$stockfish;UCI_LimitStrength=true;UCI_Elo=$level" "$games" "$ms" "$threads")
    line=$(grep '^A:' <<<"$out")
    echo "${line#A: }"
    results+=("$level $line")
done

# Prints one row per level and the overall performance rating: the rating at
# which the expected score against these opponents equals the actual score.
summary=$(printf '%s\n' "${results[@]}" | python3 -c '
import math, re, sys
rows = []
for line in sys.stdin:
    level, w, d, l = map(int, re.match(r"(\d+) A: \+(\d+) =(\d+) -(\d+)", line).groups())
    rows.append((level, w, d, l))
expected = lambda r, opp: 1 / (1 + 10 ** ((opp - r) / 400))
print("| Stockfish | Wins | Draws | Losses | Score | Performance |")
print("| ---: | ---: | ---: | ---: | ---: | ---: |")
total = played = 0
for level, w, d, l in rows:
    n, s = w + d + l, w + d / 2
    total, played = total + s, played + n
    perf = "n/a" if s in (0, n) else f"{level - 400 * math.log10(n / s - 1):.0f}"
    print(f"| {level} | {w} | {d} | {l} | {100 * s / n:.1f}% | {perf} |")
if 0 < total < played:
    lo, hi = -1000.0, 5000.0
    for _ in range(100):
        mid = (lo + hi) / 2
        got = sum(expected(mid, lv) * (w + d + l) for lv, w, d, l in rows)
        lo, hi = (mid, hi) if got < total else (lo, mid)
    print(f"\nOverall performance: {lo:.0f} ({total:g} / {played})")
else:
    print(f"\nOverall performance: undefined (scored {total:g} / {played}); change --levels")
')
echo
echo "$summary"

if $record; then
    file=docs/strength.md
    mkdir -p docs
    if [[ ! -f $file ]]; then
        printf '%s\n\n%s\n' "# Strength over time" \
            "Results of \`scripts/gauntlet.sh --record\`, newest last. Ratings are on Stockfish's UCI_Elo scale and only comparable between runs with the same settings." >"$file"
    fi
    commit=$(git rev-parse --short HEAD)
    git diff --quiet HEAD -- src Cargo.toml Cargo.lock book || commit="$commit + uncommitted changes"
    {
        printf '\n## %s, %s (%s)\n\n' "$(date +%F)" "$commit" "$(git rev-parse --abbrev-ref HEAD)"
        printf '%s games per level, %s ms per move.\n\n' "$games" "$ms"
        echo "$summary"
    } >>"$file"
    echo "Recorded in $file"
fi
