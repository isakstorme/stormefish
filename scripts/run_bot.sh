#!/usr/bin/env bash
# Runs Stormefish on Lichess. It accepts challenges but sends none; to have it
# challenge other bots too, use scripts/run_bot_matchmaking.sh. Extra arguments
# go to lichess-bot:
#
#   scripts/run_bot.sh -u    first run: upgrade the account to a bot (permanent)
#   scripts/run_bot.sh       every run after that
set -euo pipefail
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
cp lichess/config.yml lichess-bot/config.yml
if [[ ${STORMEFISH_MATCHMAKING:-0} == 1 ]]; then
    sed -i 's/^\(  allow_matchmaking:\) false/\1 true/' lichess-bot/config.yml
    if ! grep -q '^  allow_matchmaking: true' lichess-bot/config.yml; then
        echo "Could not turn on matchmaking in lichess-bot/config.yml" >&2
        exit 1
    fi
    echo "Matchmaking on: Stormefish will challenge other bots when idle."
fi
LICHESS_BOT_TOKEN=$(<"$token_file")
export LICHESS_BOT_TOKEN
cd lichess-bot
exec venv/bin/python lichess-bot.py "$@"
