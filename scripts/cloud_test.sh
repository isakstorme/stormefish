#!/usr/bin/env bash
# Like scripts/test_change.sh, but plays on GitHub's computers, which are free for a
# public repository. Tests what is pushed to GitHub, not the files on this computer.
#
#   scripts/cloud_test.sh [--quick] [--new <git ref>] [--base <git ref>]
#                         [--sprt <elo0> <elo1>] [--games <max>] [--time <time>]
#                         [--features own-games] [--ponder] [--openings unbalanced]
#   scripts/cloud_test.sh --result <run>     wait for a test and print its result
#
# --new    the branch or commit to test (default: the current branch)
# --features  build both sides with these Cargo features: own-games plays with the network
#          trained only on Stormefish's own games
# --ponder  both sides think in the opponent's time. This plays half as many games at once,
#          so it takes twice the computer hours
# --openings  the file in openings/ to start from, without .txt (default: lichess, balanced).
#          In unbalanced, one side is better, for fewer draws. Elo differences from the two
#          cannot be compared
# The other options are those of scripts/test_change.sh, with at most 20000 games.
#
# GitHub allows this for testing the project itself. Do not use it for anything
# else, such as making training data, and start with --quick.
set -euo pipefail
cd "$(dirname "$0")/.."

result() {
    local dir state
    until state=$(gh run view "$1" --json status --jq .status) && [[ $state == completed ]]; do
        sleep 30
    done
    state=$(gh run view "$1" --json conclusion,url --jq '"\(.conclusion) \(.url)"')
    if [[ $state != success* ]]; then
        echo "The test did not finish: $state" >&2
        exit 1
    fi
    dir=$(mktemp -d)
    gh run download "$1" --name summary --dir "$dir"
    cat "$dir/summary.txt"
    rm -r "$dir"
}

new=$(git rev-parse --abbrev-ref HEAD)
base=main
sprt=(0 10)
games=20000
time=5+0.05
features=
ponder=
openings=
for arg in "$@"; do
    if [[ $arg == --quick ]]; then
        sprt=(0 30)
        games=2000
        time=50
    fi
done
while [[ $# -gt 0 ]]; do
    case $1 in
        --result)
            [[ $# -eq 2 ]] || { echo "--result needs the number of a run" >&2; exit 2; }
            result "$2"; exit ;;
        --new | --base | --games | --time | --features | --openings)
            [[ $# -ge 2 ]] || { echo "$1 needs a value" >&2; exit 2; }
            declare "${1#--}=$2"; shift 2 ;;
        --ponder) ponder=true; shift ;;
        --quick) shift ;; # handled above, so that other options win
        --sprt)
            [[ $# -ge 3 ]] || { echo "--sprt needs two values" >&2; exit 2; }
            sprt=("$2" "$3"); shift 3 ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
done

git fetch --quiet origin
pushed() { # the commit on GitHub, for a branch or a commit
    git rev-parse --verify --quiet "origin/$1^{commit}" ||
        git rev-parse --verify --quiet "$1^{commit}" || { echo "no such git ref: $1" >&2; exit 2; }
}
new_commit=$(pushed "$new")
base_commit=$(pushed "$base")
if [[ -z $(git branch --remotes --contains "$new_commit") ]]; then
    echo "$new is not on GitHub: push it first" >&2
    exit 2
fi
if git diff --quiet "$base_commit" "$new_commit" -- src Cargo.toml Cargo.lock; then
    echo "Nothing to test: the engine is the same as on $base." >&2
    exit 2
fi
if ! git merge-base --is-ancestor "$base_commit" "$new_commit"; then
    echo "Warning: $new lacks commits from $base, so the match also measures those." >&2
fi
if [[ $new == "$(git rev-parse --abbrev-ref HEAD)" ]] &&
    ! git diff --quiet "$new_commit" -- src Cargo.toml Cargo.lock; then
    echo "Warning: the files here differ from $new on GitHub, which is what is tested." >&2
fi

id=$(date +%m%d-%H%M%S)
# The workflow on main learns about features with the release after 4.2, and about
# pondering and openings with the one after 4.3.
ref=main
[[ -z $features$ponder$openings ]] || ref=main-candidate
gh workflow run match.yml --ref "$ref" ${features:+-f features="$features"} ${ponder:+-f ponder=true} ${openings:+-f openings="$openings"} -f new="$new" -f base="$base" -f elo0="${sprt[0]}" \
    -f elo1="${sprt[1]}" -f games="$games" -f time="$time" -f id="$id" > /dev/null
for _ in {1..20}; do
    run=$(gh run list --workflow match.yml --limit 10 --json databaseId,displayTitle \
        --jq ".[] | select(.displayTitle | contains(\"$id\")) | .databaseId")
    [[ -z $run ]] || break
    sleep 3
done
[[ -n $run ]] || { echo "The test was started, but its run was not found. See: gh run list" >&2; exit 1; }
echo "Testing $new (${new_commit:0:7}) against $base (${base_commit:0:7})"
gh run view "$run" --json url --jq .url
echo "For the result: scripts/cloud_test.sh --result $run"
