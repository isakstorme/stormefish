#!/usr/bin/env bash
# Tunes the numbers in src/params.rs on GitHub's computers, with the method in
# examples/tune.rs. It uses what is committed here, and pushes it to a branch `tuning/...`,
# which starts the workflow .github/workflows/tune.yml.
#
#   scripts/cloud_tune.sh start <name> <pairs> [--features own-games] [--time 5+0.05]
#                               [--runs 1]
#       plays <pairs> pairs of games in all, divided over this many runs of 8 rounds.
#       Only the first run is started
#   scripts/cloud_tune.sh next <name>      starts the next run, when one has finished
#   scripts/cloud_tune.sh show <name>      prints the numbers after the last round
#
# 10,000 pairs at 5+0.05 take about 40 computer hours. The numbers are not used before they
# are written into src/params.rs, and that change must win its match like any other.
set -euo pipefail
cd "$(dirname "$0")/.."
usage() { sed -n '2,15p' "$0" >&2; exit 2; }
[[ $# -ge 2 && $2 =~ ^[a-z0-9-]+$ ]] || usage
command=$1 name=$2 branch=tuning/$2
shift 2

last_run() { gh run list --branch "$branch" --limit 1 --json databaseId,status,conclusion,url --jq "$1"; }
state() { # <file>: the numbers after the last round that finished
    local run last dir
    run=$(last_run '.[].databaseId')
    [[ -n $run ]] || { echo "$branch has no run" >&2; exit 1; }
    last=$(gh api --paginate "repos/{owner}/{repo}/actions/runs/$run/artifacts?per_page=100" \
        --jq '.artifacts[].name | select(startswith("state-"))' | sort -t- -k2 -n | tail -n 1)
    [[ -n $last ]] || { echo "nothing is finished yet" >&2; exit 1; }
    dir=$(mktemp -d)
    gh run download "$run" --name "$last" --dir "$dir"
    mv "$dir/state.txt" "$1"
    rmdir "$dir"
}
push() { # <parent commit> <state> <settings>: commits both files, without touching the files here
    local index tree commit
    index=$(mktemp -u)
    export GIT_INDEX_FILE=$index
    git read-tree "$1"
    git update-index --add --cacheinfo "100644,$(git hash-object -w "$2"),tuning/state.txt"
    git update-index --add --cacheinfo "100644,$(git hash-object -w "$3"),tuning/settings.txt"
    tree=$(git write-tree)
    unset GIT_INDEX_FILE
    rm "$index"
    commit=$(git commit-tree "$tree" -p "$1" -m "Tuning: $name, $(head -n 1 "$2")")
    git push --quiet origin "$commit:refs/heads/$branch"
    echo "Started. The runs: gh run list --branch $branch"
}

files=$(mktemp -d)
trap 'rm -f "$files"/*.txt; rmdir "$files"' EXIT
case $command in
    start)
        [[ $# -ge 1 && $1 =~ ^[0-9]+$ ]] || usage
        pairs=$1 features= time=5+0.05 runs=1
        shift
        while [[ $# -gt 0 ]]; do
            case $1 in
                --features | --time | --runs) [[ $# -ge 2 ]] || usage; declare "${1#--}=$2"; shift 2 ;;
                *) usage ;;
            esac
        done
        [[ -z $(git status --porcelain -- src examples Cargo.toml) ]] || { echo "commit your changes first" >&2; exit 2; }
        [[ -z $(git ls-remote origin "refs/heads/$branch") ]] || { echo "$branch exists: use another name" >&2; exit 2; }
        # 10 jobs in each of 8 rounds.
        each=$(( (pairs + 80 * runs - 1) / (80 * runs) ))
        # A job may take 2 hours, enough for about 500 pairs at 5+0.05.
        (( each <= 300 )) || { echo "too many games for each job: use --runs $(( (pairs + 23999) / 24000 )) or more" >&2; exit 2; }
        cargo run --release --quiet --features "tune${features:+,$features}" --target-dir target/tune \
            --example tune -- start "$(( each * 80 * runs ))" > "$files/state.txt"
        echo "${features:-normal} $time $each" > "$files/settings.txt"
        push "$(git rev-parse HEAD)" "$files/state.txt" "$files/settings.txt"
        ;;
    next)
        [[ $(last_run '.[] | "\(.status) \(.conclusion)"') == 'completed success' ]] || {
            echo "the last run did not finish well: $(last_run '.[].url')" >&2; exit 1; }
        git fetch --quiet origin "$branch"
        parent=$(git rev-parse FETCH_HEAD)
        # GitHub needs a moment to show a new run.
        [[ $(gh run list --branch "$branch" --limit 1 --json headSha --jq '.[].headSha') == "$parent" ]] || {
            echo "the next run was already started" >&2; exit 1; }
        state "$files/state.txt"
        read -r _ played total < "$files/state.txt"
        (( played < total )) || { echo "all $total pairs were played" >&2; exit 1; }
        git show "$parent:tuning/settings.txt" > "$files/settings.txt"
        push "$parent" "$files/state.txt" "$files/settings.txt"
        ;;
    show)
        state "$files/state.txt"
        cat "$files/state.txt"
        ;;
    *) usage ;;
esac
