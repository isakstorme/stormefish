#!/usr/bin/env bash
# Starts a UCI engine without playing: checks that it has the options Hash and Threads,
# accepts the values used for the rating, answers, and quits. Prints what it says at the start.
#
#   scripts/check_engine.sh <program>
set -euo pipefail
output=$(printf '%s\n' uci 'setoption name Hash value 128' 'setoption name Threads value 1' isready quit |
    timeout 60 "$1") || { echo "$1 did not quit normally" >&2; exit 1; }
output=${output//$'\r'/}
grep -E '^(id|option) ' <<<"$output"
for line in 'option name Hash type spin' 'option name Threads type spin' uciok readyok; do
    grep -q "^$line" <<<"$output" || { echo "$1 did not say: $line" >&2; exit 1; }
done
