#!/usr/bin/env bash
# Runs Stormefish on Lichess like scripts/run_bot.sh, and also challenges other
# bots after it has been idle for a while. The challenges it sends (time
# controls, rated or casual, opponent ratings) are set under `matchmaking:` in
# lichess/config.yml. Extra arguments go to lichess-bot.
set -euo pipefail
STORMEFISH_MATCHMAKING=1 exec "$(dirname "$0")/run_bot.sh" "$@"
