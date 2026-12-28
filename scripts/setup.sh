#!/usr/bin/env bash
# Prepares a fresh clone for playing on Lichess: checks the requirements, builds
# the engine and installs lichess-bot. Does not contact Lichess or need a token.
# Safe to run again.
set -euo pipefail
cd "$(dirname "$0")/.."

# The lichess-bot version Stormefish was last tested with (2026.12.11.1).
bridge_url=https://github.com/lichess-bot-devs/lichess-bot
bridge_commit=e403e60f283a9da0ef7307a916f623f0ab7b192c

fail() {
    echo "setup: $*" >&2
    exit 1
}

for tool in git curl; do
    command -v "$tool" >/dev/null || fail "$tool is not installed"
done
command -v cargo >/dev/null || fail "Rust is not installed; get it from https://rustup.rs"
command -v python3 >/dev/null || fail "Python 3.11 or newer is not installed"
python3 -c 'import sys; sys.exit(sys.version_info < (3, 11))' ||
    fail "Python 3.11 or newer is needed, found $(python3 --version)"
minor=$(rustc --version | sed -E 's/^rustc 1\.([0-9]+).*/\1/')
[[ $minor =~ ^[0-9]+$ && $minor -ge 85 ]] ||
    fail "Rust 1.85 or newer is needed, found $(rustc --version); try: rustup update"

echo "Building the engine..."
cargo build --release
printf 'uci\nquit\n' | target/release/stormefish | grep -q '^uciok' ||
    fail "the engine was built but does not respond"

if [[ -d lichess-bot ]]; then
    if [[ $(git -C lichess-bot rev-parse HEAD 2>/dev/null) != "$bridge_commit" ]]; then
        echo "Note: keeping your lichess-bot, which is not the tested version."
    fi
else
    echo "Downloading lichess-bot..."
    # Use a temporary name, so an interrupted download is not mistaken for a finished one.
    partial=target/lichess-bot.partial
    rm -rf "$partial"
    git clone --quiet "$bridge_url" "$partial"
    git -C "$partial" -c advice.detachedHead=false checkout --quiet "$bridge_commit"
    mv "$partial" lichess-bot
fi

echo "Installing lichess-bot's Python packages..."
python3 -m venv lichess-bot/venv ||
    fail "cannot create a Python environment; on Debian or Ubuntu: sudo apt install python3-venv"
lichess-bot/venv/bin/python -m pip install --quiet --disable-pip-version-check \
    -r lichess-bot/requirements.txt

echo
echo "Setup finished."
if [[ ! -s lichess.token ]]; then
    echo "Next, on your own computer, start the bot for the first time with: scripts/run_bot.sh -u"
    echo "This turns your Lichess account into a bot account, which cannot be undone."
else
    echo "Start the bot with: scripts/run_bot.sh"
fi
