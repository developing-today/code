#!/usr/bin/env bash
# Oracle: manifest commit state, age and Drive bytes, using a closed rclone fixture.
set -euo pipefail
d=$(mktemp -d)
trap 'rm -rf -- "$d"' EXIT
cat >"$d/rclone" <<'FAKE'
#!/usr/bin/env bash
set -eu
case "$1 $2" in
  'lsf --dirs-only') printf '%s\n' 1001-1/ 100-1/ ;;
  'lsf --files-only') [[ "$3" == */1001-1 ]] && echo queue.sql.gz || printf '%s\n' queue.sql.gz verified.json ;;
  'cat fixture:'*) printf '{"format":1,"source":"fleet-queue","archive":"queue.sql.gz","archive_bytes":42,"sha256":"%064d","tables":{"tasks":3},"exported_at":"2026-12-27T12:00:00Z"}\n' 0 ;;
  'lsjson --stat') echo "{\"Size\":${FQ_TEST_BYTES:-42},\"IsDir\":false}" ;;
  *) exit 97 ;;
esac
FAKE
chmod +x "$d/rclone"
export PATH="$d:$PATH"
verify="$(dirname "$0")/../bin/verify_queue_drive_freshness.sh"
FQ_VERIFY_NOW_EPOCH=$(date -u -d '2026-12-27T13:00:00Z' +%s) bash "$verify" fixture:
if FQ_TEST_BYTES=43 FQ_VERIFY_NOW_EPOCH=$(date -u -d '2026-12-27T13:00:00Z' +%s) bash "$verify" fixture:; then
  echo "invalid snapshot unexpectedly accepted" >&2
  exit 1
fi
if FQ_VERIFY_NOW_EPOCH=$(date -u -d '2026-12-29T13:00:00Z' +%s) bash "$verify" fixture:; then
  echo "invalid snapshot unexpectedly accepted" >&2
  exit 1
fi
