#!/usr/bin/env bash
# Tests whether the engine in the working tree is stronger than the one on main:
# builds both and plays them against each other with SPRT (see examples/match.rs)
# until the result is clear.
#
#   scripts/test_change.sh [--quick] [--base <git ref>] [--sprt <elo0> <elo1>]
#                          [--games <max>] [--time <time>] [--threads N]
#
# --quick  only look for a big gain: --sprt 0 30 --time 50 --games 2000, unless you
#          give those yourself. Usually takes a few hundred games. A pass is good
#          evidence of a gain; a fail only means it is not a big one.
# --base   what to compare with (default main)
# --sprt   the question asked (default 0 10: does it gain about 10 Elo?). Use
#          -10 0 for a simplification that only must not lose strength.
# --games  the most games to play without a clear result (default 20000)
# --time   a clock in seconds plus seconds per move (default 5+0.05), or a whole
#          number of milliseconds for every move, such as 50: faster, but it does
#          not test time management
#
# Uncommitted changes are included. Everything is built in target/test-change/,
# so target/release, which a running bot uses, is left alone. The output is
# saved there too, and ends with a summary for the commit message.
set -euo pipefail
cd "$(dirname "$0")/.."

base=main
sprt=(0 10)
games=20000
time=5+0.05
threads=$(( $(nproc) / 2 > 0 ? $(nproc) / 2 : 1 ))
for arg in "$@"; do
    if [[ $arg == --quick ]]; then
        sprt=(0 30)
        games=2000
        time=50
    fi
done
while [[ $# -gt 0 ]]; do
    case $1 in
        --base | --games | --time | --threads)
            [[ $# -ge 2 ]] || { echo "$1 needs a value" >&2; exit 2; }
            declare "${1#--}=$2"; shift 2 ;;
        --quick) shift ;; # handled above, so that other options win
        --sprt)
            [[ $# -ge 3 ]] || { echo "--sprt needs two values" >&2; exit 2; }
            sprt=("$2" "$3"); shift 3 ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
done

if ! base_commit=$(git rev-parse --verify --quiet "$base^{commit}"); then
    echo "no such git ref: $base" >&2
    exit 2
fi
engine_files=(src Cargo.toml Cargo.lock)
if git diff --quiet "$base_commit" -- "${engine_files[@]}"; then
    echo "Nothing to test: the engine is the same as on $base." >&2
    exit 2
fi

dir=target/test-change
mkdir -p "$dir"
log=$dir/$(date +%F_%H%M%S).log

run() {
    local new old
    new=$(git rev-parse --short HEAD)
    git diff --quiet HEAD -- "${engine_files[@]}" || new="$new + uncommitted changes"
    old="$base ($(git rev-parse --short "$base_commit"))"
    echo "Testing $new on $(git rev-parse --abbrev-ref HEAD) against $old"
    if ! git merge-base --is-ancestor "$base_commit" HEAD; then
        echo "Warning: this branch lacks commits from $base, so the match also measures those." >&2
    fi

    # tar -m gives the files the current time, so cargo always rebuilds them.
    rm -rf "$dir/base-src"
    mkdir "$dir/base-src"
    git archive "$base_commit" | tar -xm -C "$dir/base-src"
    CARGO_TARGET_DIR=$dir/base cargo build --release --quiet \
        --manifest-path "$dir/base-src/Cargo.toml" --bin stormefish
    CARGO_TARGET_DIR=$dir/new cargo build --release --quiet --bin stormefish --example match

    local out
    # Versions up to 4.2 have a book of their own; later ones ignore OwnBook.
    out=$("$dir/new/release/examples/match" "$dir/new/release/stormefish;OwnBook=false" \
        "$dir/base/release/stormefish;OwnBook=false" "$games" "$time" "$threads" \
        --openings openings/lichess.txt --sprt "${sprt[@]}")

    echo
    echo "=== Summary (A is the change)"
    local pace="$time (seconds + seconds per move)"
    [[ $time == *+* ]] || pace="$time ms per move"
    echo "Match against $old, $pace, 1 thread:"
    echo "$out"
}

run 2>&1 | tee "$log"
echo "Log: $log"
