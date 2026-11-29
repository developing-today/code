#!/usr/bin/env bash
W=~/workspace/goals/code-repo-issue-resolution/hidden_files/census-2026-11-29/work-code-2
cd ~
FG=~/tools/fleet
for N in "$@"; do
  (
    OUT=$W/sum-$N.txt
    {
      echo "=== ISSUE $N ==="
      timeout 60 $FG gh api repos/developing-today/code/issues/$N --jq '"TITLE: \(.title)\nSTATE: \(.state)  ID: \(.id)\nLABELS: \([.labels[].name]|join(", "))\nASSIGNEES: \([.assignees[].login]|join(", "))\nBODY:\n\(.body // "")"' 2>&1 | head -c 6000
      echo
      echo "--- COMMENTS (last 4) ---"
      timeout 90 $FG gh api "repos/developing-today/code/issues/$N/comments?per_page=100" --paginate --jq '.[] | "\(.created_at) \(.user.login): \((.body // "") | gsub("\n";" ") | .[0:220])"' 2>&1 | tail -4
      echo "--- BLOCKED_BY ---"
      timeout 60 $FG gh api repos/developing-today/code/issues/$N/dependencies/blocked_by --jq '.[] | "\(.number) \(.state) \(.title)"' 2>&1 | head -10
    } > "$OUT" 2>&1
  ) &
done
wait
echo done
