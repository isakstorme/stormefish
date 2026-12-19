#!/usr/bin/env bash
# Runs every check on the current working tree and ends with a summary:
#
#   1. build        engine, tools and examples
#   2. tests        cargo test: unit tests, UCI tests, puzzle file check
#   3. puzzles      tactical puzzles solved (examples/puzzles.rs)
#   4. vs base      match against the engine on --base (default main), skipped
#                   when the engine's sources are the same as there
#   5. gauntlet     games against Stockfish at several strengths (scripts/gauntlet.sh)
#
#   scripts/full_test.sh [--quick] [--no-games] [--base <git ref>] [--threads N] [--record]
#
# --quick     fewer games and faster puzzles: about 5 minutes instead of 30
# --no-games  only steps 1 to 3
# --record    append the gauntlet result to docs/strength.md
# The whole output is also saved in target/full-test/.
set -uo pipefail # no -e: each step checks its own commands, so one failure doesn't hide the rest
cd "$(dirname "$0")/.."

quick=false
games=true
base=main
threads=$(( $(nproc) / 2 > 0 ? $(nproc) / 2 : 1 ))
record=()
while [[ $# -gt 0 ]]; do
    case $1 in
        --quick) quick=true; shift ;;
        --no-games) games=false; shift ;;
        --base) base=$2; shift 2 ;;
        --threads) threads=$2; shift 2 ;;
        --record) record=(--record); shift ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
done
if $quick; then
    puzzle_ms=50 match_games=40 gauntlet_games=20 ms=100
else
    puzzle_ms=200 match_games=200 gauntlet_games=100 ms=100
fi

mkdir -p target/full-test
log=target/full-test/$(date +%F_%H%M%S).log
exec > >(tee "$log") 2>&1

summary=()
step() { # name, command...
    local name=$1 start=$SECONDS
    shift
    echo
    echo "=== $name"
    if "$@"; then
        summary+=("$(printf '%-10s ok      %4ss  %s' "$name" $((SECONDS - start)) "${note:-}")")
    else
        summary+=("$(printf '%-10s FAILED  %4ss' "$name" $((SECONDS - start)))")
        failed=true
    fi
    note=""
}
failed=false
note=""

build() { cargo build --release --all-targets; }

tests() { cargo test --release; }

puzzles() {
    if [[ ! -f examples/puzzles.rs || ! -f puzzles/lichess.csv ]]; then
        note="skipped: no puzzle files"
        return
    fi
    local out
    out=$(target/release/examples/puzzles "$puzzle_ms" "$threads") || return
    sed -n '/^By rating/,$p' <<<"$out"
    note=$(grep '^Solved' <<<"$out")
}

versus_base() {
    if ! git rev-parse --verify --quiet "$base^{commit}" >/dev/null; then
        echo "no such git ref: $base" >&2
        return 1
    fi
    if git diff --quiet "$base" -- src Cargo.toml Cargo.lock book; then
        note="skipped: engine same as $base"
        echo "$note"
        return
    fi
    # Build the base engine in its own checkout, kept between runs.
    local tree=target/base-tree
    git worktree prune
    if [[ -d $tree ]]; then
        git -C "$tree" checkout --quiet --detach "$base" || return
    else
        git worktree add --quiet --detach "$tree" "$base" || return
    fi
    CARGO_TARGET_DIR=target/base-build cargo build --release --quiet \
        --manifest-path "$tree/Cargo.toml" --bin stormefish || return
    local out
    out=$(target/release/examples/match "target/release/stormefish;OwnBook=false" \
        "target/base-build/release/stormefish;OwnBook=false" "$match_games" "$ms" "$threads") || return
    echo "$out"
    note="vs $base: $(tr '\n' ' ' <<<"$out" | sed 's/^A: //')"
}

gauntlet() {
    local out
    out=$(scripts/gauntlet.sh --games "$gauntlet_games" --ms "$ms" --threads "$threads" "${record[@]}") || return
    echo "$out"
    note=$(grep '^Overall' <<<"$out")
}

echo "Full test of $(git rev-parse --short HEAD) on $(git rev-parse --abbrev-ref HEAD)$($quick && echo ', quick')"
step build build
if $failed; then
    games=false
else
    step tests tests
    step puzzles puzzles
fi
if $games && ! $failed; then
    step "vs base" versus_base
    step gauntlet gauntlet
fi

echo
echo "=== Summary"
printf '%s\n' "${summary[@]}"
echo "Log: $log"
! $failed
