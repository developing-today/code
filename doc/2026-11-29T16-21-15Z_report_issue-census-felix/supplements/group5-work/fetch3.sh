#!/usr/bin/env bash
# usage: fetch3.sh <slice-file> <worker-id> — merges base + comments + blocked_by into data/<n>.json
W=~/workspace/goals/code-repo-issue-resolution/hidden_files/census-2026-11-29/group5-work
cd ~
WK=$2
while read -r n; do
  out=$W/data/$n.json
  [ -s "$out" ] && continue
  timeout 120 ~/tools/fleet gh api "repos/developing-today/code/issues/$n/comments?per_page=100" --paginate > $W/c-$WK.json 2>/dev/null
  [ -s $W/c-$WK.json ] || echo '[]' > $W/c-$WK.json
  timeout 60 ~/tools/fleet gh api repos/developing-today/code/issues/$n/dependencies/blocked_by > $W/b-$WK.json 2>/dev/null
  [ -s $W/b-$WK.json ] || echo '[]' > $W/b-$WK.json
  jq --slurpfile comments $W/c-$WK.json --slurpfile blocked $W/b-$WK.json \
    '. + {comments: [$comments[0][] | {user:.user.login, created_at, body:(.body // "" | .[0:900])}], blocked_by: [$blocked[0][] | {number, state, title}]} | del(.comments_count)' \
    $W/base/$n.json > "$out.tmp" && mv "$out.tmp" "$out"
  echo "done $n" >> $W/fetch3-$WK.log
done < "$W/$1"
echo "WORKER $WK COMPLETE" >> $W/fetch3-$WK.log
