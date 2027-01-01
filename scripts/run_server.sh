#!/usr/bin/env bash
# Runs the bot on a server instead of on this computer. Run it here, not on the server.
#
#   scripts/run_server.sh               start it, or update it and start it again; it only
#                                       accepts challenges
#   scripts/run_server_matchmaking.sh   the same, and it also challenges other bots
#   scripts/run_server.sh --log         show its output; Ctrl-C only stops showing it
#   scripts/run_server.sh --stop        stop it
#
# The bot stops only after its current game, on both computers. The server needs Ubuntu
# 24.04 and a login with an SSH key. The first run asks for its address and prepares it,
# which takes a few minutes, and then asks for the Lichess token. To use another server,
# delete server.conf.
set -euo pipefail
# After Ctrl-C, never go on to the next step.
trap 'exit 130' INT
cd "$(dirname "$0")/.."

conf=server.conf # ignored by git: the login, and the path of the private key
if [[ ! -s $conf ]]; then
    read -rp "Login and address of the server, such as ubuntu@203.0.113.5: " login
    read -erp "Path of the private key file: " key
    key=${key/#\~/$HOME}
    [[ $login == *@* && -r $key ]] || { echo "No such login or key file" >&2; exit 1; }
    chmod 600 "$key" # ssh refuses a key that others can read
    printf '%s\n%s\n' "$login" "$key" >"$conf"
fi
{ read -r login; read -r key; } <"$conf"
on_server() { # [-t] <command>
    ssh -i "$key" -o StrictHostKeyChecking=accept-new -o ServerAliveInterval=30 "$@"
}

case ${1:-} in
    --log) on_server -t "$login" 'journalctl --user -u stormefish -n 50 -f'; exit ;;
    --stop)
        echo "Stopping the bot on the server after its current game..."
        on_server "$login" 'systemctl --user disable --quiet stormefish; systemctl --user stop stormefish'
        exit ;;
    '') ;;
    *) echo "usage: scripts/run_server.sh [--log | --stop]" >&2; exit 2 ;;
esac

on_server "$login" 'bash -s' <<'EOF'
set -euo pipefail
if [[ ! -d ~/stormefish ]]; then
    echo "Preparing the server..."
    command -v git >/dev/null || { sudo apt-get update -q; sudo apt-get install -y -q git; } </dev/null
    # Under another name first, so that an interrupted download is not mistaken for all of it.
    rm -rf ~/stormefish.partial
    git clone --quiet --branch main-candidate https://github.com/isakstorme/stormefish ~/stormefish.partial
    mv ~/stormefish.partial ~/stormefish
fi
# Also after a first run that was interrupted.
if [[ ! -d ~/stormefish/lichess-bot/venv ]] || ! loginctl show-user "$USER" | grep -q Linger=yes; then
    ~/stormefish/scripts/setup_server.sh </dev/null
fi
EOF
if ! on_server "$login" 'test -s ~/stormefish/lichess.token'; then
    on_server -t "$login" 'STORMEFISH_ONLY_TOKEN=1 ~/stormefish/scripts/run_bot.sh'
fi

# First, because the bot plays on if this fails.
on_server "$login" 'git -C ~/stormefish pull --quiet --ff-only'
# Two copies on one account keep disconnecting each other. The stop on the server is a command
# of its own: if you interrupt this script while it waits, nothing starts the bot later.
scripts/stop_bot.sh
echo "Stopping the bot on the server after its current game, if it runs..."
on_server "$login" 'systemctl --user stop stormefish 2>/dev/null || true'
echo "Starting the bot on the server..."
on_server "$login" "matchmaking=${STORMEFISH_MATCHMAKING:-0} bash -s" <<'EOF'
set -euo pipefail
mkdir -p ~/.config/systemd/user
cp ~/stormefish/lichess/stormefish.service ~/.config/systemd/user/
echo "STORMEFISH_MATCHMAKING=$matchmaking" >~/.config/stormefish.env
systemctl --user daemon-reload
systemctl --user enable --quiet stormefish
since=$(date +%s)
systemctl --user start stormefish
for _ in {1..60}; do
    if journalctl --user -u stormefish --since "@$since" -o cat | grep "now connected" >/dev/null; then
        echo "The bot is online. See its output with: scripts/run_server.sh --log"
        exit
    fi
    if journalctl --user -u stormefish --since "@$since" -o cat | grep "Offline until" >/dev/null; then
        echo "The bot runs, but stays offline for now: it has played its 100 games against bots."
        echo "See when it comes back with: scripts/run_server.sh --log"
        exit
    fi
    sleep 5
done
echo "The bot has not connected in 5 minutes. See: scripts/run_server.sh --log" >&2
exit 1
EOF
