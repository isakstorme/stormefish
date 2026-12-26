#!/usr/bin/env bash
# Makes training data: Stormefish plays itself and saves the positions.
#
#   training/make_data.sh <seed> <positions> [folder]
#
# Each seed gives other games; the same seed gives the same ones again. The file
# is <folder>/games-seed<seed>.bin (default folder: data). It stops after 11 hours
# at most, because Kaggle ends a session after 12, and keeps what it has made.
set -euo pipefail
[[ $# -ge 2 ]] || { echo "usage: $0 <seed> <positions> [folder]" >&2; exit 2; }
seed=$1 positions=$2 folder=$(realpath -m "${3:-data}")
cd "$(dirname "$0")/.."
source training/install_rust.sh

git log -1 --format='Stormefish %h'
cargo build --release --quiet --example selfplay
mkdir -p "$folder"
file=$folder/games-seed$seed.bin
[[ ! -e $file ]] || { echo "$file already exists" >&2; exit 1; }
status=0
timeout 11h target/release/examples/selfplay play "$file" "$positions" "$(nproc)" "$seed" || status=$?
# 124: stopped by the time limit, which is fine.
[[ $status -eq 0 || $status -eq 124 ]] || exit "$status"
target/release/examples/selfplay check "$file"
ls -lh "$file"
