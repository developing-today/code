#!/usr/bin/env bash
# Contract pins for pm-scheduled.yml self-pin step (#28781 lane-KM):
# the OIDC token curl must stay bounded, and the pin must stay
# fail-closed on a non-SHA workflow commit.
set -euo pipefail
cd "$(dirname "$0")/../.."
wf=.github/workflows/pm-scheduled.yml
grep -Fq 'curl -fsS --connect-timeout 10 --max-time 30' "$wf" || {
  echo "pm-scheduled self-pin curl lost its bound (#28781)" >&2
  exit 1
}
grep -Fq "grep -Eq '^[0-9a-f]{40}\$'" "$wf" || {
  echo "pm-scheduled self-pin lost its full-SHA fail-closed check" >&2
  exit 1
}
grep -Fq 'refusing to check out an unpinned revision' "$wf" || {
  echo "pm-scheduled self-pin lost its unpinned-ref refusal" >&2
  exit 1
}
echo "pm-scheduled-self-pin contract ok"
