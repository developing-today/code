#!/usr/bin/env bash
# Verify freshness of the newest committed backup, without querying D1.
set -euo pipefail
base=${1:?Drive snapshot directory is required}
now=${FQ_VERIFY_NOW_EPOCH:-$(date -u +%s)}
entries="$(rclone lsf --dirs-only "$base" | sort -Vr)"
while IFS= read -r entry; do
  [[ $entry =~ ^[0-9]+-[0-9]+/$ ]] || continue
  path="$base/${entry%/}"
  files="$(rclone lsf --files-only "$path")"
  if ! grep -Fxq 'verified.json' <<<"$files"; then
    # An upload interrupted before commit is not publishable.
    continue
  fi
  manifest="$(rclone cat "$path/verified.json")"
  jq -e '.source == "fleet-queue" and
    ((.format == 1 and .archive == "queue.sql.gz" and
      (.sha256 | type == "string" and test("^[a-f0-9]{64}$"))) or
     (.format == 2 and .archive == "delta-gzip-sql")) and
    (.archive_bytes | type == "number" and . > 0) and
    (.tables.tasks | type == "number" and . > 0)' <<<"$manifest" >/dev/null
  epoch="$(date -u -d "$(jq -er .exported_at <<<"$manifest")" +%s)"
  age=$((now - epoch))
  if ((age < 0 || age > 32 * 3600)); then
    echo "::error::Latest verified Fleet Queue Drive snapshot is stale or future dated"
    exit 1
  fi
  if [[ "$(jq -er .format <<<"$manifest")" == 2 ]]; then
    python3 "$(dirname "$0")/queue_drive_delta.py" check-available "$base" <<<"$manifest"
  else
    expected="$(jq -er .archive_bytes <<<"$manifest")"
    actual="$(rclone lsjson --stat "$path/queue.sql.gz" | jq -er 'select(.IsDir == false) | .Size')"
    if [[ $expected != "$actual" ]]; then
      echo "::error::Verified Fleet Queue Drive snapshot size differs from its manifest"
      exit 1
    fi
  fi
  echo "FLEET_QUEUE_DRIVE_FRESHNESS_OK: newest verified snapshot is ${age}s old"
  exit 0
done <<<"$entries"
echo "::error::No committed Fleet Queue snapshot found on Drive"
exit 1
