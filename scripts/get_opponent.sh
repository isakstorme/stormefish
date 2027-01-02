#!/usr/bin/env bash
# Downloads an opponent from scripts/opponents.txt or opponents-own-games.txt, and checks that it is the right file.
#
#   scripts/get_opponent.sh <name> <program file to write>
set -euo pipefail
name=$1 program=$2
folder=$(dirname "$0")
line=$(cat "$folder"/opponents*.txt | grep -m 1 "^$name ") || { echo "$name is not in $folder/opponents*.txt" >&2; exit 2; }
read -r _ _ _ sum url path <<<"$line"
download=$(mktemp)
trap 'rm -f "$download"' EXIT
curl -sSfL --retry 3 -o "$download" "$url"
sha256sum --check --quiet <<<"$sum  $download"
if [[ $url == *.tar.gz ]]; then
    tar -xzOf "$download" "$path" > "$program"
elif [[ -n $path ]]; then
    unzip -p "$download" "$path" > "$program"
else
    cp "$download" "$program"
fi
chmod +x "$program"
