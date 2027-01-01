#!/usr/bin/env bash
# Trains a network on an NVIDIA graphics card, for example on Kaggle.
#
#   training/train.sh <name> <output folder> <superbatches> <games.bin>...
#   training/train.sh <name> <output folder> <superbatches> leela|leela-2022|leela-bt4|leela-mixed
#
# "leela" downloads games of Leela Chess Zero (10.8 GB) instead of using our own, and
# "leela-2022" those of the next month too (10.4 GB more, compressed), mixed. "leela-bt4"
# takes newer ones (28 GB), scored again by a stronger network. "leela-mixed" takes the
# first and as many of the newer ones (20 GB), mixed. Their licence is in training/README.md.
# LEELA_GB takes only the first part of each file, for a trial.
#
# HIDDEN is the number of hidden values (default 128). KING_BUCKETS=yes gives each area in
# src/king_buckets.rs its own input weights (default no). ATTACKS=attacked, hanging or both
# gives a piece other weights if it is attacked, attacked and not defended, or for each case
# of attacked and defended (default none). LAYERS=8 or 16 adds small layers between the hidden
# values and the score, of so many values and then 32 (default none). RESULT_SHARE is how much of the
# game's result to learn, from 0 to 1 (default 0.3); the rest comes from the score. The
# learning rate falls from FIRST_RATE to LAST_RATE. The other settings are at the top of
# training/trainer/src/main.rs. For example:
#
#   HIDDEN=256 training/train.sh second /kaggle/working 30 games-seed*.bin
#
# Mixed positions and checkpoints go to $WORK (default /tmp/training), and the finished
# network to <output folder>/<name>-<hidden>/<name>-<hidden>.bin.
set -euo pipefail
[[ $# -ge 4 ]] || { echo "usage: $0 <name> <output folder> <superbatches> <games.bin>...|leela|leela-2022|leela-bt4|leela-mixed" >&2; exit 2; }
# These revisions, so that every training uses the same files.
leela=(https://huggingface.co/datasets/official-stockfish/master-binpacks/resolve/1e095a758c630bc58d0b6dac4da44fcd38ac89c2/test80-2022-08-aug-16tb7p.v6-dd.min.binpack)
leela_september=https://huggingface.co/datasets/linrock/test80-2022/resolve/93fa96f0a8cf0cef120dc6f5a75eee6549f54324/test80-2022-09-sep-16tb7p.v6-dd.min.binpack.zst
bt4=https://huggingface.co/datasets/xushawn/test80-bt4-relabel/resolve/9945c84208fed94cc3ff7b6c19fdcc60d56f3ce1/test80-2024
leela_bt4=("$bt4"-{01-jan,02-feb,03-mar}-2tb7p.min-v2.v6.relabel-BT4-tf13tune-histfix.binpack)
leela_gb=${LEELA_GB:-}
name=$1 output=$(realpath -m "$2") superbatches=$3
shift 3
hidden=${HIDDEN:-128} king_buckets=${KING_BUCKETS:-no} attacks=${ATTACKS:-none} layers=${LAYERS:-none} result_share=${RESULT_SHARE:-0.3} first_rate=${FIRST_RATE:-0.001} last_rate=${LAST_RATE:-0.00001}
# The engine updates the hidden values in blocks of 128.
[[ $hidden =~ ^[1-9][0-9]*$ ]] && (( hidden % 128 == 0 )) \
    || { echo "HIDDEN must be a multiple of 128, not '$hidden'" >&2; exit 2; }
[[ $king_buckets == yes || $king_buckets == no ]] \
    || { echo "KING_BUCKETS must be yes or no, not '$king_buckets'" >&2; exit 2; }
[[ $attacks =~ ^(none|attacked|hanging|both)$ ]] \
    || { echo "ATTACKS must be none, attacked, hanging or both, not '$attacks'" >&2; exit 2; }
[[ $layers =~ ^(none|8|16)$ ]] || { echo "LAYERS must be none, 8 or 16, not '$layers'" >&2; exit 2; }
[[ $result_share =~ ^(0(\.[0-9]+)?|1(\.0+)?)$ ]] \
    || { echo "RESULT_SHARE must be from 0 to 1, such as 0.1, not '$result_share'" >&2; exit 2; }
[[ $superbatches =~ ^[1-9][0-9]*$ ]] \
    || { echo "superbatches must be a number, not '$superbatches'" >&2; exit 2; }
[[ $leela_gb =~ ^([1-9][0-9]*)?$ ]] || { echo "LEELA_GB must be a whole number, not '$leela_gb'" >&2; exit 2; }
network=$name-$hidden # the trainer names its checkpoints the same way
games=() urls=()
case $* in
    leela) urls=("${leela[@]}") ;;
    leela-2022) urls=("${leela[@]}" "$leela_september") ;;
    leela-bt4) urls=("${leela_bt4[@]}") ;;
    leela-mixed) urls=("${leela[@]}" "${leela_bt4[0]}") ;;
    *) for file in "$@"; do games+=("$(realpath -e "$file")"); done ;;
esac
work=$(realpath -m "${WORK:-/tmp/training}")
for old in "$output/$network" "$work/checkpoints/$network"-*; do
    [[ ! -e $old ]] || { echo "$old already exists: remove it or choose another name" >&2; exit 1; }
done
cd "$(dirname "$0")/.."
source training/install_rust.sh
[[ "${urls[*]}" != *.zst ]] || command -v zstd > /dev/null || { apt-get -qq update && apt-get -qq install -y zstd; }

nvidia-smi --query-gpu=name,driver_version --format=csv,noheader \
    || { echo "No NVIDIA graphics card found. On Kaggle, set Accelerator to a GPU." >&2; exit 1; }
export CUDA_PATH=${CUDA_PATH:-/usr/local/cuda}
if [[ ! -e $CUDA_PATH/lib64/libnvrtc.so ]]; then
    echo "No CUDA Toolkit in $CUDA_PATH. Set CUDA_PATH to its folder." >&2
    ls -d /usr/local/cuda* 2>/dev/null >&2 || true
    exit 1
fi
# The driver's own library can lie outside the folders the linker searches, or
# lack the name without a version.
libcuda=$(ldconfig -p | awk '/libcuda\.so/ {print $NF; exit}')
if [[ -z $libcuda ]]; then
    libcuda=$(find / -name 'libcuda.so*' -not -path '/proc/*' 2>/dev/null | head -n 1 || true)
fi
[[ -n $libcuda ]] || { echo "libcuda.so not found" >&2; exit 1; }
mkdir -p "$work/lib"
ln -sf "$libcuda" "$work/lib/libcuda.so"
export RUSTFLAGS="-L native=$work/lib"
export LD_LIBRARY_PATH="$(dirname "$libcuda"):$CUDA_PATH/lib64:${LD_LIBRARY_PATH:-}"

git log -1 --format='Stormefish %h'
cargo build --release --quiet --locked --features cuda --manifest-path training/trainer/Cargo.toml
trainer=$PWD/training/trainer/target/release/trainer
cd "$work"
data=$work/data
if [[ ${#games[@]} -gt 0 ]]; then
    "$trainer" prepare "$data" "${games[@]}"
else
    data=$work/data-leela
    df -h "$work"
    first_part=()
    [[ -z $leela_gb ]] || first_part=(--range "0-$((leela_gb * 1000000000 - 1))")
    files=()
    for i in "${!urls[@]}"; do
        files+=("$work/download-$i.binpack")
        if [[ ${urls[i]} == *.zst ]]; then
            curl -sSfL "${first_part[@]}" -o "${files[i]}.zst" "${urls[i]}"
            # The first part of a compressed file ends in the middle, which zstd reports.
            zstd -dcq "${files[i]}.zst" > "${files[i]}" || [[ -n $leela_gb ]]
            rm "${files[i]}.zst"
        else
            curl -sSfL "${first_part[@]}" -o "${files[i]}" "${urls[i]}"
        fi
    done
    "$trainer" prepare-leela "$data" "${files[@]}"
    rm "${files[@]}"
fi
"$trainer" train "$data" "$name" "$hidden" "$king_buckets" "$attacks" "$layers" "$result_share" "$superbatches" "$first_rate" "$last_rate"
mapfile -t networks < <(ls -v checkpoints/"$network"-*/quantised.bin)
"$trainer" evaluate "$data" "$attacks" "${networks[@]}"
last=checkpoints/$network-$superbatches
"$trainer" scores "$attacks" "$last/quantised.bin"
mkdir -p "$output/$network"
cp -r "$last/." "$output/$network/"
mv "$output/$network/quantised.bin" "$output/$network/$network.bin"
ls -lh "$output/$network"
