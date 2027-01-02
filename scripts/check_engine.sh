#!/usr/bin/env bash
# Starts a UCI engine for one move: checks that it has the options Hash and Threads,
# accepts the values used for the rating, answers, finds a move, and quits. Prints what it says at the start.
#
#   scripts/check_engine.sh <program>
set -euo pipefail
# Waits before quitting: some engines read "quit" before they have answered.
output=$({
    printf '%s\n' uci 'setoption name Hash value 128' 'setoption name Threads value 1' isready \
        'position startpos moves e2e4' 'go movetime 500'
    sleep 4
    echo quit
} | timeout 60 "$1") || {
    code=$?
    (( code != 124 )) || { echo "$1 did not quit" >&2; exit 1; }
    # Harmless for the games, when it has answered everything below.
    echo "Note: $1 ended with error code $code after \"quit\""
}
output=${output//$'\r'/}
grep -E '^(id|option) ' <<<"$output"
for line in 'option name Hash type spin' 'option name Threads type spin' uciok readyok 'bestmove [a-h]'; do
    grep -q "^$line" <<<"$output" || { echo "$1 did not say: $line" >&2; exit 1; }
done
