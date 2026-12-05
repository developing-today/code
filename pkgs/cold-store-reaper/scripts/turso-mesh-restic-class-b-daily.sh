#!/usr/bin/env bash
# Daily class-B Turso mesh invocation. The full command line is parsed
# strictly before launching Turso, the Restic runner, or any helper.
set -euo pipefail

usage_error() {
  printf 'turso-mesh-restic-class-b-daily: %s\n' "$1" >&2
  printf 'usage: turso-mesh-restic-class-b-daily.sh (--date YYYY-MM-DD | --today)\n' >&2
  exit 2
}

date_value=""
date_mode=""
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
export_one="${TURSO_MESH_EXPORT_ONE:-${script_dir}/turso-mesh-export-one.sh}"
restic_bin="${RESTIC_BIN:-restic}"
compress_cmd="${TURSO_MESH_RESTIC_COMPRESS_CMD:-zstd -q -c}"
work_dir="${TURSO_MESH_RESTIC_WORK_DIR:-${TMPDIR:-/tmp}/turso-mesh-restic-class-b}"

[[ -f $runner ]] || {
  printf 'turso-mesh-restic-class-b-daily: Restic runner is unavailable\n' >&2
  exit 1
}
[[ -x $export_one ]] || {
  printf 'turso-mesh-restic-class-b-daily: class-B exporter is unavailable or not executable\n' >&2
  exit 1
}

# Capture the complete runtime inventory before the runner can start any
# exporter or Restic operation. A failed or empty list is never treated as
# a successful empty backup cohort.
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
if [[ -z ${inventory_names//[[:space:]]/} ]]; then
  printf 'turso-mesh-restic-class-b-daily: Turso database inventory contains no databases\n' >&2
  exit 1
fi

export_cmd="\"${export_one}\" --class b --db \"{db}\" --dump \"{dump}\" --sqlite \"{sqlite}\""
if printf '%s\n' "$inventory_names" | "$python_bin" "$runner" run \
  --inventory - \
  --date "$date_value" \
  --repo "$repository" \
  --export-cmd "$export_cmd" \
  --work "$work_dir" \
  --restic-bin "$restic_bin" \
  --compress-cmd "$compress_cmd" \
  --password-env "$password_env"; then
  exit 0
else
  exit $?
fi
