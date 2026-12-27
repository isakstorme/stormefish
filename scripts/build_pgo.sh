#!/usr/bin/env bash
# Builds Stormefish with profile-guided optimization: the compiler first records which
# code the engine uses most, then builds it again with that knowledge. Not faster than a
# normal build when last measured (see docs/tools.md), so compare them before using it.
#
#   scripts/build_pgo.sh            the engine becomes target/pgo/stormefish
#   scripts/build_pgo.sh <file>     the engine becomes <file>
#
# The last line it prints is the path of the engine. It plays exactly the same moves as
# a normal build, which the script checks with the bench, and runs on the same
# processors. It needs `rustup component add llvm-tools`. Everything is built in
# target/pgo/, so target/release, which a running bot uses, is left alone.
#
# The method is from the rustc book:
# https://doc.rust-lang.org/rustc/profile-guided-optimization.html
set -euo pipefail
project=$(cd "$(dirname "$0")/.." && pwd -P)
dir=$project/target/pgo

if [[ $# -gt 1 || ${1:-} == -* ]]; then
    echo "usage: scripts/build_pgo.sh [<file>]" >&2
    exit 2
fi
output=$(realpath -m -- "${1:-$dir/stormefish}")
if [[ -d $output ]]; then
    echo "$output is a directory; give the name of the engine file" >&2
    exit 2
fi
cd "$project"

host=$(rustc -vV | sed -n 's/^host: //p')
profdata=$(rustc --print sysroot)/lib/rustlib/$host/bin/llvm-profdata
if [[ ! -x $profdata ]]; then
    echo "llvm-profdata is missing; install it with: rustup component add llvm-tools" >&2
    exit 1
fi

# Cargo does not see that a profile has changed, so start without the last builds.
profiles=$dir/profiles
rm -rf "$profiles" "$dir/record" "$dir/optimized"
mkdir -p "$profiles"

# Builds the engine in $dir/<name>. The flags replace those of RUSTFLAGS, and may contain
# a path with spaces. --target keeps them away from build scripts.
build() { # <name> [<flag for rustc>]
    CARGO_ENCODED_RUSTFLAGS=${2:-} cargo build --release --quiet --locked --bin stormefish \
        --target "$host" --target-dir "$dir/$1" >&2
}
engine() { echo "$dir/$1/$host/release/stormefish"; }
nodes() { "$(engine "$1")" bench | sed -n 's/^Nodes: //p'; }

# Searches as in a game: four threads, and a table larger than the processor's cache.
play() {
    local fen
    echo "setoption name OwnBook value false"
    echo "setoption name Threads value 4"
    echo "setoption name Hash value 256"
    for fen in "${positions[@]}"; do
        echo "position fen $fen"
        echo "go movetime 2000"
        sleep 2.2 # the next command would stop the search
    done
}
positions=(
    "r1bqkbnr/pp1ppppp/2n5/2p5/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 2 3"
    "r2q1rk1/pp2bppp/2n1bn2/3p4/3P4/2NB1N2/PP3PPP/R1BQ1RK1 w - - 0 11"
    "8/5pk1/4p1p1/1r2P2p/3R3P/5PP1/5K2/8 w - - 0 40"
)

echo "Building a normal engine, to compare with..." >&2
build normal
echo "Building an engine that records what it does..." >&2
build record "-Cprofile-generate=$profiles"
echo "Recording..." >&2
"$(engine record)" bench >&2
play | "$(engine record)" >/dev/null
"$profdata" merge -o "$profiles/merged.profdata" "$profiles"
echo "Building the optimized engine..." >&2
build optimized "-Cprofile-use=$profiles/merged.profdata"

expected=$(nodes normal)
actual=$(nodes optimized)
if [[ -z $expected || $actual != "$expected" ]]; then
    echo "The bench counts ${actual:-no} nodes, but ${expected:-none} in a normal build" >&2
    exit 1
fi
echo "The bench counts $actual nodes, as in a normal build." >&2

# Copy then rename, so a program using the old file is not disturbed.
mkdir -p "$(dirname "$output")"
cp "$(engine optimized)" "$output.new"
mv -f "$output.new" "$output"
echo "$output"
