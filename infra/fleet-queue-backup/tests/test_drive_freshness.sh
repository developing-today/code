#!/usr/bin/env bash
# Oracle: manifest commit state, age and Drive bytes, using a closed rclone fixture.
set -euo pipefail
d=$(mktemp -d)
trap 'rm -rf -- "$d"' EXIT
cat >"$d/rclone" <<'FAKE'
#!/usr/bin/env bash
set -eu
case "$1 $2" in
  'lsf --dirs-only')
    [[ "${FQ_TEST_NO_COMMIT:-0}" == 0 ]] || { echo 1001-1/; exit 0; }
    printf '%s\n' 1001-1/ 100-1/
    ;;
  'lsf --files-only') [[ "$3" == */1001-1 ]] && echo queue.sql.gz || printf '%s\n' queue.sql.gz verified.json ;;
  'cat fixture:'*/queue.sql.gz)
    [[ "${FQ_TEST_DENY:-0}" == 0 ]] || exit 9
    printf %s "${FQ_TEST_PAYLOAD:-archive-bytes}"
    ;;
  'cat fixture:'*/verified.json)
    digest=$(printf %s archive-bytes | sha256sum | cut -d' ' -f1)
    printf '{"format":1,"source":"fleet-queue","archive":"queue.sql.gz","archive_bytes":42,"sha256":"%s","tables":{"tasks":3},"exported_at":"2026-12-27T12:00:00Z"}\n' "$digest" ;;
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

status_at() {
  local datetime=$1 mode=$2 expected=$3 code=0
  FQ_VERIFY_NOW_EPOCH=$(date -u -d "$datetime" +%s) bash "$verify" fixture: "$mode" || code=$?
  if [[ $code != "$expected" ]]; then
    printf 'Expected %s, got %s (%s, %s)\n' "$expected" "$code" "$datetime" "$mode" >&2
    return 1
  fi
}

# A late daily slot after a successful fallback sees a recent committed
# archive and doesn't launch another backup; manual verification never does.
FQ_TEST_DENY=1 status_at '2026-12-28T01:00:00Z' daily 0
FQ_TEST_DENY=1 status_at '2026-12-28T12:00:00Z' daily 42
FQ_TEST_DENY=1 status_at '2026-12-28T12:00:00Z' catch-up 0
status_at '2026-12-28T14:00:00Z' catch-up 42
status_at '2026-12-29T13:00:00Z' catch-up 42
status_at '2026-12-27T11:00:00Z' catch-up 1
FQ_TEST_BYTES=43 status_at '2026-12-28T14:00:00Z' catch-up 1
FQ_TEST_NO_COMMIT=1 status_at '2026-12-28T14:00:00Z' catch-up 1
FQ_TEST_PAYLOAD=archive-bitflip status_at '2026-12-28T14:00:00Z' catch-up 1
FQ_TEST_DENY=1 status_at '2026-12-28T14:00:00Z' catch-up 9
