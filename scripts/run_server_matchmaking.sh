#!/usr/bin/env bash
# Runs the bot on a server like scripts/run_server.sh, and also challenges other bots.
set -euo pipefail
STORMEFISH_MATCHMAKING=1 exec "$(dirname "$0")/run_server.sh" "$@"
