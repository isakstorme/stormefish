#!/usr/bin/env bash
# Stops the bot that runs from this checkout, if there is one, and waits until it has
# finished its current game.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ -d lichess-bot ]] || exit 0

bot_dir=$(cd lichess-bot && pwd -P)
running_bots() {
    local pid
    for pid in $(pgrep -u "$(id -u)" -f 'lichess-bot\.py' || true); do
        # Without /proc (macOS) every lichess-bot of this user counts.
        if [[ ! -d /proc || $(readlink "/proc/$pid/cwd" 2>/dev/null) == "$bot_dir" ]]; then
            echo "$pid"
        fi
    done
}
old_bots=$(running_bots)
[[ -n $old_bots ]] || exit 0
echo "Stopping the bot that is already running (pid $(echo $old_bots))."
echo "It finishes its current game first; press Ctrl-C to give up waiting."
kill -INT $old_bots
while [[ -n $(running_bots) ]]; do
    sleep 2
done
