#!/usr/bin/env bash
# Rebuilds book/stormeman.book from a player's Lichess games.
#
#   scripts/update_book.sh              download the games (needs LICHESS_BOT_TOKEN)
#   scripts/update_book.sh games.pgn    use a PGN you already downloaded
set -euo pipefail
cd "$(dirname "$0")/.."

player=Stormeman100100
if [[ $# -gt 0 ]]; then
    pgn=$1
else
    : "${LICHESS_BOT_TOKEN:?set it to a Lichess API token, or pass a PGN file}"
    mkdir -p data
    pgn=data/games.pgn
    echo "Downloading games; Lichess throttles this, so expect it to take a while..."
    # The header goes through stdin to keep the token out of the process list.
    printf 'header = "Authorization: Bearer %s"\n' "$LICHESS_BOT_TOKEN" |
        curl --config - --fail --show-error -H 'Accept: application/x-chess-pgn' -o "$pgn.part" \
            "https://lichess.org/api/games/user/$player?perfType=bullet,blitz,rapid&rated=true&clocks=false&evals=false&opening=false"
    mv "$pgn.part" "$pgn"
fi

# Build to a temporary file: the engine embeds the book, so never leave a broken one.
cargo run --release --quiet --bin bookgen -- "$pgn" "$player" book/new.tmp
mv book/new.tmp book/stormeman.book
cargo build --release
