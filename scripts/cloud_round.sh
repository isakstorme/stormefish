#!/usr/bin/env bash
# Used by the GitHub workflow (.github/workflows/match.yml), not by hand: adds up the
# results so far and decides how many games each job plays in the next round.
#
#   scripts/cloud_round.sh <match tool> <max games> <jobs> <elo0> <elo1> [result files...]
#
# Prints a summary. The last line is "next=<games per job>", 0 when finished. Rounds
# grow with the games played, from 1,000 to 4,000 games, so 7 rounds are 20,000 games.
set -euo pipefail
match=$1 max=$2 jobs=$3 elo0=$4 elo1=$5
shift 5
played=0
if [[ $# -gt 0 ]]; then
    summary=$("$match" total "$@" --sprt "$elo0" "$elo1")
    echo "$summary"
    # Each file starts with wins, draws and losses.
    played=$(cat "$@" | awk '{n += $1 + $2 + $3} END {print n}')
    if ! grep -q 'no decision yet' <<<"$summary"; then
        echo "next=0"
        exit
    fi
fi
games=$played
(( games >= 1000 )) || games=1000
(( games <= 4000 )) || games=4000
(( games <= max - played )) || games=$(( max - played ))
if (( games <= 0 )); then
    echo "next=0"
else
    # An even number, since each opening is played with both colours.
    echo "next=$(( (games + 2 * jobs - 1) / (2 * jobs) * 2 ))"
fi
