#!/usr/bin/env bash
# Daily class-B Turso mesh invocation. The full command line is parsed
# strictly before launching Turso, the Restic runner, or any helper. The
# validated runner JSON is atomically persisted as the latest run record
# for the laptop-backups watchdog and is also written to stdout/journal.
set -euo pipefail

usage_error() {
  printf 'turso-mesh-restic-class-b-daily: %s\n' "$1" >&2
  printf 'usage: turso-mesh-restic-class-b-daily.sh (--date YYYY-MM-DD | --today) [--no-retention] [--drive-only]\n' >&2
  exit 2
}

date_value=""
date_mode=""
retention=()
drive_only=0
while (($#)); do
  case "$1" in
  --date)
    [[ -z $date_mode ]] || usage_error '--date and --today are mutually exclusive and may appear only once'
    (($# >= 2)) || usage_error '--date requires YYYY-MM-DD'
    [[ -n $2 && $2 != --* ]] || usage_error '--date requires YYYY-MM-DD'
    date_mode='explicit'
    date_value="$2"
    shift 2
    ;;
  --today)
    [[ -z $date_mode ]] || usage_error '--date and --today are mutually exclusive and may appear only once'
    date_mode='today'
    shift
    ;;
  --no-retention)
    retention=(--no-retention)
    shift
    ;;
  --drive-only)
    drive_only=1
    shift
    ;;
  *) usage_error "unexpected argument: $1" ;;
  esac
done

[[ -n $date_mode ]] || usage_error 'one of --date or --today is required'
if [[ $date_mode == 'explicit' ]]; then
  [[ $date_value =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] || usage_error '--date must be YYYY-MM-DD'
  date_bin="${DATE_BIN:-date}"
  if ! normalized_date=$("$date_bin" -u -d "$date_value" +%F 2>/dev/null) ||
    [[ $normalized_date != "$date_value" ]]; then
    usage_error '--date must be a valid calendar date in YYYY-MM-DD form'
  fi
else
  date_bin="${DATE_BIN:-date}"
  if ! date_value=$("$date_bin" -u +%F 2>/dev/null) ||
    [[ ! $date_value =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]]; then
    printf 'turso-mesh-restic-class-b-daily: could not read the current UTC date\n' >&2
    exit 1
  fi
fi

repository="${TURSO_MESH_RESTIC_REPOSITORY:-}"
[[ -n $repository ]] || {
  printf 'turso-mesh-restic-class-b-daily: TURSO_MESH_RESTIC_REPOSITORY is not set\n' >&2
  exit 1
}
if [ "$drive_only" = 1 ] && [[ $repository != rclone:backupdrive:?* ]]; then
  printf 'turso-mesh-restic-class-b-daily: scheduled run requires dedicated backup Drive\n' >&2
  exit 1
fi
[[ -n ${TURSO_PLATFORM_API_TOKEN:-} ]] || {
  printf 'turso-mesh-restic-class-b-daily: TURSO_PLATFORM_API_TOKEN is not set\n' >&2
  exit 1
}

password_env="${TURSO_MESH_RESTIC_PASSWORD_ENV:-RESTIC_PASSWORD}"
[[ $password_env =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]] || {
  printf 'turso-mesh-restic-class-b-daily: TURSO_MESH_RESTIC_PASSWORD_ENV must name an environment variable\n' >&2
  exit 1
}
if [[ ! -v $password_env || -z ${!password_env-} ]]; then
  printf 'turso-mesh-restic-class-b-daily: required environment variable %s is not set\n' "$password_env" >&2
  exit 1
fi

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
turso_bin="${TURSO_BIN:-turso}"
python_bin="${PYTHON_BIN:-python3}"
runner="${TURSO_MESH_RESTIC_RUNNER:-${script_dir}/turso-mesh-restic-runner.py}"
freshness_updater="${TURSO_MESH_RESTIC_FRESHNESS_UPDATER:-${script_dir}/turso-mesh-class-b-freshness.py}"
export_one="${TURSO_MESH_EXPORT_ONE:-${script_dir}/turso-mesh-export-one.sh}"
restic_bin="${RESTIC_BIN:-restic}"
compress_cmd="${TURSO_MESH_RESTIC_COMPRESS_CMD:-zstd -q -c}"
work_dir="${TURSO_MESH_RESTIC_WORK_DIR:-${TMPDIR:-/tmp}/turso-mesh-restic-class-b}"
run_record="${TURSO_MESH_RESTIC_RUN_RECORD:-${HOME}/backups/mesh/class-b-last-run.json}"
freshness_record="${TURSO_MESH_RESTIC_LAST_SUCCESS_RECORD:-${HOME}/backups/mesh/class-b-last-success.json}"

[[ -f $runner ]] || {
  printf 'turso-mesh-restic-class-b-daily: Restic runner is unavailable\n' >&2
  exit 1
}
[[ -f $freshness_updater ]] || {
  printf 'turso-mesh-restic-class-b-daily: freshness updater is unavailable\n' >&2
  exit 1
}
[[ -x $export_one ]] || {
  printf 'turso-mesh-restic-class-b-daily: class-B exporter is unavailable or not executable\n' >&2
  exit 1
}

# Capture the complete runtime inventory before the runner can start any
# exporter or Restic operation. A failed or empty list is never treated as
# a successful empty backup cohort.
if [[ $drive_only == 1 ]]; then
  # Scheduled jobs already have a platform token for export-turso.sh.
  # Do not depend on an interactive CLI login or its active organization.
  org="${TURSO_ORG:-dezren39}"
  if [[ ! $org =~ ^[A-Za-z0-9][A-Za-z0-9_-]*$ ]]; then
    printf 'turso-mesh-restic-class-b-daily: invalid Turso organization\n' >&2
    exit 1
  fi
  # Keep the token out of argv, as in export-turso.sh. No redirects.
  escaped="${TURSO_PLATFORM_API_TOKEN//\\/\\\\}"
  escaped="${escaped//\"/\\\"}"
  if ! inventory=$(printf 'header = "Authorization: Bearer %s"\n' "$escaped" |
    curl --disable --config - -fsS --max-time 60 "https://api.turso.tech/v1/organizations/${org}/databases"); then
    printf 'turso-mesh-restic-class-b-daily: Platform API inventory failed\n' >&2
    exit 1
  fi
  unset escaped
  if ! inventory_names=$(printf '%s\n' "$inventory" | "$python_bin" -c '
import json
import re
import sys

try:
    payload = json.load(sys.stdin)
    rows = payload["databases"] if isinstance(payload, dict) else payload
    if not isinstance(rows, list) or not rows:
        raise ValueError()
    names = [row["Name"] for row in rows]
    if any(not isinstance(name, str) or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_-]*", name) for name in names):
        raise ValueError()
    if len(names) != len(set(names)):
        raise ValueError()
except (KeyError, TypeError, ValueError):
    raise SystemExit("invalid Platform API database inventory")
print("\n".join(names))
'); then
    printf 'turso-mesh-restic-class-b-daily: could not parse Platform API database inventory\n' >&2
    exit 1
  fi
else
  if ! inventory=$("$turso_bin" db list); then
    printf 'turso-mesh-restic-class-b-daily: Turso database inventory failed\n' >&2
    exit 1
  fi
  inventory="${inventory//$'\r'/}"
  if [[ -z ${inventory//[[:space:]]/} ]]; then
    printf 'turso-mesh-restic-class-b-daily: Turso database inventory is empty\n' >&2
    exit 1
  fi

  # `turso db list` prints a human-readable table (NAME, LOCATIONS, URL),
  # not the planner's one-name-per-line format. Keep only the first column,
  # and require the expected header so an output-format change fails closed.
  if ! inventory_names=$(printf '%s\n' "$inventory" | "$python_bin" -c '
import sys

lines = [line.split() for line in sys.stdin if line.strip()]
if not lines or lines[0][0] != "NAME":
    raise SystemExit("unexpected turso db list output: missing NAME header")
for fields in lines[1:]:
    print(fields[0])
'); then
    printf 'turso-mesh-restic-class-b-daily: could not parse Turso database inventory\n' >&2
    exit 1
  fi
fi
if [[ -z ${inventory_names//[[:space:]]/} ]]; then
  printf 'turso-mesh-restic-class-b-daily: Turso database inventory contains no databases\n' >&2
  exit 1
fi

export_cmd="\"${export_one}\" --class b --db \"{db}\" --dump \"{dump}\" --sqlite \"{sqlite}\""
umask 077
record_dir="$(dirname -- "$run_record")"
if ! mkdir -p -- "$record_dir"; then
  printf 'turso-mesh-restic-class-b-daily: could not create run-record directory\n' >&2
  exit 1
fi
record_tmp="$(mktemp "$record_dir/.class-b-last-run.XXXXXX")" || {
  printf 'turso-mesh-restic-class-b-daily: could not create temporary run record\n' >&2
  exit 1
}
trap 'rm -f -- "${record_tmp:-}"' EXIT
if printf '%s\n' "$inventory_names" | "$python_bin" "$runner" run \
  --inventory - \
  --date "$date_value" \
  --repo "$repository" \
  --export-cmd "$export_cmd" \
  --work "$work_dir" \
  --restic-bin "$restic_bin" \
  --compress-cmd "$compress_cmd" \
  --password-env "$password_env" "${retention[@]}" >"$record_tmp"; then
  runner_status=0
else
  runner_status=$?
fi
if ! "$python_bin" - "$record_tmp" "$date_value" <<'PYEOF'
import json, sys
try:
    with open(sys.argv[1], encoding="utf-8") as handle:
        record = json.load(handle)
except (OSError, ValueError):
    raise SystemExit(1)
if not isinstance(record, dict):
    raise SystemExit(1)
outcomes = record.get("outcomes")
names = record.get("databases") if isinstance(record, dict) else None
if (
    record.get("class") != "B"
    or record.get("date") != sys.argv[2]
    or not isinstance(record.get("generated_at"), str)
    or not isinstance(record.get("cohort"), int)
    or not 0 <= record["cohort"] < 14
    or not isinstance(record.get("ok"), bool)
    or not isinstance(names, list)
    or not all(isinstance(name, str) for name in names)
    or len(names) != len(set(names))
    or not isinstance(outcomes, dict)
    or not set(names).issubset(outcomes)
    or not all(isinstance(value, str) for value in outcomes.values())
    or record["ok"] != all(value == "ok" for value in outcomes.values())
):
    raise SystemExit(1)
PYEOF
then
  printf 'turso-mesh-restic-class-b-daily: runner did not produce a valid class-B run record; preserving prior record\n' >&2
  exit 1
fi
if ! mv -f -- "$record_tmp" "$run_record"; then
  printf 'turso-mesh-restic-class-b-daily: could not publish class-B run record\n' >&2
  exit 1
fi
record_tmp=""
if ! printf '%s\n' "$inventory_names" | "$python_bin" "$freshness_updater" update \
  --run-record "$run_record" --inventory - --state "$freshness_record" >/dev/null; then
  printf 'turso-mesh-restic-class-b-daily: could not update per-database freshness record\n' >&2
  exit 1
fi
cat -- "$run_record"
exit "$runner_status"
