#!/usr/bin/env bash
# Runs Stormefish on Lichess. It accepts challenges but sends none; to have it
# challenge other bots too, use scripts/run_bot_matchmaking.sh, and to play in bot
# tournaments as well, scripts/run_bot_tournaments.py. Extra arguments go to lichess-bot. A copy already running is stopped after its current game.
#
#   scripts/run_bot.sh -u    first run: upgrade the account to a bot (permanent)
#   scripts/run_bot.sh       every run after that
set -euo pipefail
# Without this, a service that is stopped during the build would go on and start the bot.
trap 'exit 130' INT
cd "$(dirname "$0")/.."

token_file=lichess.token # ignored by git
if [[ ! -d lichess-bot/venv ]]; then
    echo "lichess-bot is not installed; run scripts/setup.sh first" >&2
    exit 1
fi
# Prints the account a token belongs to, or fails if it cannot run a bot.
token_account() {
    curl -sS -m 20 -X POST --data-binary @- https://lichess.org/api/token/test <<<"$1" |
        python3 -c '
import json, sys
info = next(iter(json.load(sys.stdin).values()), None)
if not info:
    sys.exit("Lichess does not recognise that token.")
if "bot:play" not in info["scopes"].split(","):
    sys.exit("That token lacks the \"Play games with the bot API\" permission.")
print(info["userId"])'
}

while [[ ! -s $token_file ]]; do
    read -rsp "Paste the bot account's Lichess token (it stays hidden): " token
    echo
    token=${token//[[:space:]]/}
    [[ -n $token ]] || continue
    account=$(token_account "$token") || continue
    read -rp "This token belongs to '$account'. Use it? [y/N] " answer
    [[ $answer == [yY]* ]] || continue
    (umask 077 && printf '%s\n' "$token" >"$token_file")
done

cargo build --release --quiet
# Stormefish's additions to lichess-bot; applied once, kept across restarts.
patch=lichess/lichess-bot.patch
if ! git -C lichess-bot apply --reverse --check "../$patch" 2>/dev/null; then
    git -C lichess-bot apply "../$patch" ||
        echo "Warning: $patch does not apply to this lichess-bot; running without it." >&2
fi
# Lichess lets an account have one event stream at a time, so two copies of the
# bot keep disconnecting each other. Stop a copy already running from this
# checkout first; it finishes its current game before it quits.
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
if [[ -n $old_bots ]]; then
    echo "Stopping the bot that is already running (pid $(echo $old_bots))."
    echo "It finishes its current game first; press Ctrl-C to give up waiting."
    kill -INT $old_bots
    while [[ -n $(running_bots) ]]; do
        sleep 2
    done
fi
cp lichess/config.yml lichess-bot/config.yml
if [[ ${STORMEFISH_MATCHMAKING:-0} == 1 ]]; then
    sed -i 's/^\(  allow_matchmaking:\) false/\1 true/' lichess-bot/config.yml
    if ! grep -q '^  allow_matchmaking: true' lichess-bot/config.yml; then
        echo "Could not turn on matchmaking in lichess-bot/config.yml" >&2
        exit 1
    fi
    echo "Matchmaking on: Stormefish will challenge other bots when idle."
fi
if [[ ${STORMEFISH_CHALLENGES:-1} == 0 ]]; then
    # For scripts/run_bot_tournaments.py: only accept challenges from itself, so from nobody.
    sed -i 's/^challenge:.*/&\n  allow_list: [stormefish]/' lichess-bot/config.yml
    if ! grep -q '^  allow_list: \[stormefish\]' lichess-bot/config.yml; then
        echo "Could not turn off challenges in lichess-bot/config.yml" >&2
        exit 1
    fi
    echo "Challenges off: Stormefish only plays in the tournament."
fi
LICHESS_BOT_TOKEN=$(<"$token_file")
export LICHESS_BOT_TOKEN
# Keep the computer awake until the bot (this process, after exec) has stopped: asleep,
# it would lose its game on time. In its own session, so that Ctrl-C does not end it
# while the bot finishes a game.
if command -v systemd-inhibit >/dev/null; then
    env -u LICHESS_BOT_TOKEN setsid systemd-inhibit --what=sleep --who=Stormefish \
        --why="Playing on Lichess" tail --pid=$$ -f /dev/null &
else
    echo "Warning: systemd-inhibit not found; the computer may go to sleep during a game." >&2
fi
cd lichess-bot
exec venv/bin/python lichess-bot.py "$@"
