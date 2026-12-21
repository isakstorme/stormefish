#!/usr/bin/env bash
# Builds Stormefish and installs it as a standalone engine for chess programs
# such as Scid, En Croissant or Arena:
#
#   scripts/install_engine.sh             installs bin/stormefish in this project
#   scripts/install_engine.sh <directory> installs <directory>/stormefish
#
# Point the chess program at the installed file once; running this again
# replaces it with a build of the current checkout. The build uses its own
# target directory, so the bot's target/release/stormefish is left alone, and
# it is tuned for this computer's processor.
set -euo pipefail
project=$(cd "$(dirname "$0")/.." && pwd -P)

# A directory given on the command line is relative to where you are; the
# default bin/ (ignored by git) is in the project. Chess programs need the
# absolute path.
dest_dir=${1:-$project/bin}
mkdir -p "$dest_dir"
dest_dir=$(cd "$dest_dir" && pwd -P)
cd "$project"
dest=$dest_dir/stormefish
build_dir=target/install

echo "Building the engine..."
RUSTFLAGS="${RUSTFLAGS:-} -C target-cpu=native" \
    cargo build --release --quiet --target-dir "$build_dir"
binary=$build_dir/release/stormefish
printf 'uci\nquit\n' | "$binary" | grep -q '^uciok' || {
    echo "install_engine: the built engine does not answer 'uci'" >&2
    exit 1
}

# Copy then rename, so a chess program using the old file is not disturbed.
cp "$binary" "$dest.new"
mv -f "$dest.new" "$dest"

version=$(git describe --always --dirty 2>/dev/null || echo unknown)
cat <<MSG
Installed $dest (from $version).

In your chess program, add a new UCI engine (in Scid: the analysis engines list
under Tools) with
  command:   $dest
  directory: $dest_dir
Raise Threads and Hash in the engine's options for deeper analysis.
MSG
