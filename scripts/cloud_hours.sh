#!/usr/bin/env bash
# Prints how many computer hours the matches on GitHub have used in one day (UTC):
# the running time of all jobs of match.yml, rating.yml and tune.yml started that day.
#
#   scripts/cloud_hours.sh [YYYY-MM-DD]     default: today
set -euo pipefail
cd "$(dirname "$0")/.."
day=${1:-$(date -u +%F)}
total=0
for workflow in match.yml rating.yml tune.yml; do
    for run in $(gh run list --workflow "$workflow" --created "$day" --limit 200 \
        --json databaseId --jq '.[].databaseId'); do
        # A job that is still running counts until now.
        seconds=$(gh api --paginate "repos/{owner}/{repo}/actions/runs/$run/jobs?per_page=100" \
            --jq '.jobs[] | select(.started_at != null and .conclusion != "skipped" and .status != "queued")
                | ((.completed_at // (now | todate)) | fromdate) - (.started_at | fromdate)' |
            awk '{ sum += $1 } END { print int(sum) }')
        total=$((total + seconds))
    done
done
awk -v day="$day" -v s="$total" 'BEGIN { printf "%s: %.0f computer hours\n", day, s / 3600 }'
