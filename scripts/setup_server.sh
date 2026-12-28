#!/usr/bin/env bash
# Prepares an Ubuntu 24.04 server to run the bot day and night. Run it on the server, in
# ~/stormefish, as a user who may use sudo. Safe to run again.
#
#   sudo apt-get update && sudo apt-get install -y git
#   git clone --branch main-candidate https://github.com/isakstorme/stormefish ~/stormefish
#   ~/stormefish/scripts/setup_server.sh
#
# It does not start the bot and does not need the token: see the end.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $PWD == "$HOME/stormefish" ]] || { echo "Stormefish must be in ~/stormefish" >&2; exit 1; }

sudo apt-get update -q
sudo apt-get install -y -q build-essential curl git python3-venv
export PATH="$HOME/.cargo/bin:$PATH"
command -v cargo >/dev/null ||
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
scripts/setup.sh

mkdir -p ~/.config/systemd/user
cp lichess/stormefish.service ~/.config/systemd/user/
systemctl --user daemon-reload
# Without this, the bot would stop when you log out.
sudo loginctl enable-linger "$USER"

cat <<'EOF'

The server is ready. Only one copy of the bot can run at a time, so first stop it
everywhere else. Then start it here by hand once. It asks for the token:

  ~/stormefish/scripts/run_bot_matchmaking.sh

Stop it with Ctrl-C when it has connected, and let the server run it from now on:

  systemctl --user enable --now stormefish   start it, also after a restart of the server
  journalctl --user -u stormefish -f         see its output
  systemctl --user stop stormefish           stop it after its current game
EOF
