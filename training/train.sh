#!/usr/bin/env bash
# Trains a network on an NVIDIA graphics card, for example on Kaggle.
#
#   training/train.sh <name> <output folder> <superbatches> <games.bin>...
#
# The settings are at the top of training/trainer/src/main.rs. Mixed positions and
# checkpoints go to $WORK (default /tmp/training), and the finished network to
# <output folder>/<name>.
set -euo pipefail
[[ $# -ge 4 ]] || { echo "usage: $0 <name> <output folder> <superbatches> <games.bin>..." >&2; exit 2; }
name=$1 output=$(realpath -m "$2") superbatches=$3
shift 3
games=()
for file in "$@"; do games+=("$(realpath -e "$file")"); done
work=${WORK:-/tmp/training}
cd "$(dirname "$0")/.."
source training/install_rust.sh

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
"$trainer" prepare "$work/data" "${games[@]}"
"$trainer" train "$work/data" "$name" "$superbatches"
mapfile -t networks < <(ls -v checkpoints/"$name"-*/quantised.bin)
"$trainer" evaluate "$work/data" "${networks[@]}"
mkdir -p "$output/$name"
cp -r "checkpoints/$name-$superbatches/." "$output/$name/"
ls -lh "$output/$name"
