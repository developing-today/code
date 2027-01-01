#!/usr/bin/env bash
# Execute the actual sweep with a frozen clock and an offline Actions API.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
sed -n '/^        run: |$/,$p' workflows/stale-run-sweeper.yml | tail -n +2 | sed 's/^          //' > "$tmp/sweep"
bash -n "$tmp/sweep"
export GITHUB_REPOSITORY=fixture/code GITHUB_RUN_ID=99 THRESHOLD_HOURS=2
export GITHUB_STEP_SUMMARY="$tmp/summary" calls="$tmp/calls"
unset GH_TOKEN GITHUB_TOKEN
python3() {
  # Noon UTC, two-hour cutoff.
  echo 2026-01-01T10:00:00Z
}
gh() {
  local old=2026-01-01T09:50:00Z recent=2026-01-01T11:55:00Z
  local status=in_progress updated=$old id
  case "$*" in
    *--paginate*status=queued*)
      printf '%s\037queued\037%s\037%s\037main\037%s\037fixture/code\037queued\n' 1 "$old" "$old" def 2 "$recent" "$recent" abc 3 "$old" "$old" def
      ;;
    *--paginate*status=in_progress*)
      for id in 4 5 6 7 8 99; do
        printf '%s\037in_progress\037%s\037%s\037main\037%s\037fixture/code\037fleet-smoke\n' "$id" "$old" "$old" abc
      done
      ;;
    */branches/main*) echo def ;;
    *'POST '*)
      echo "$*" >> "$calls"
      if [[ $* == */1/* ]]; then echo 'HTTP 409'; return 1; fi
      ;;
    */4/jobs*) echo 1 ;; # Healthy at 130 of 150 minutes.
    */5/jobs*) return 1 ;;
    */jobs*) echo 0 ;;
    */runs/*)
      case "$2" in
        */1|*/2) status=queued ;;
        */7) updated=$recent ;;
        */8) return 1 ;;
      esac
      printf '{"status":"%s","updated_at":"%s","run_started_at":"%s"}\n' "$status" "$updated" "$old"
      ;;
    *) return 1 ;;
  esac
}
export -f gh python3
DRY_RUN=true bash "$tmp/sweep"
[[ ! -e $calls ]]
for id in 3 4 5 7 8; do grep -q "keep run $id " "$GITHUB_STEP_SUMMARY"; done
grep -q 'skip run 99 ' "$GITHUB_STEP_SUMMARY"
for id in 1 2 6; do grep -q "would cancel run $id " "$GITHUB_STEP_SUMMARY"; done
DRY_RUN=false bash "$tmp/sweep"
diff -u - "$calls" <<'POSTS'
api -X POST repos/fixture/code/actions/runs/1/cancel
api -X POST repos/fixture/code/actions/runs/1/force-cancel
api -X POST repos/fixture/code/actions/runs/2/cancel
api -X POST repos/fixture/code/actions/runs/6/cancel
POSTS
grep -q 'ghost_uncancellable 1' "$GITHUB_STEP_SUMMARY"
