#!/usr/bin/env bash
# Prepares an Ubuntu 24.04 server to run the bot day and night. scripts/run_server.sh runs it
# on the server the first time. Safe to run again. Does not start the bot or need the token.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $PWD == "$HOME/stormefish" ]] || { echo "Stormefish must be in ~/stormefish" >&2; exit 1; }

sudo apt-get update -q
sudo apt-get install -y -q build-essential curl git python3-venv
export PATH="$HOME/.cargo/bin:$PATH"
command -v cargo >/dev/null ||
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
scripts/setup.sh

# Without this, the bot would stop when you log out.
sudo loginctl enable-linger "$USER"
