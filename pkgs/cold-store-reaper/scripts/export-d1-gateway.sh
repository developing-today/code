#!/usr/bin/env bash
# export-d1-gateway.sh — cold-store snapshot of the active fleet-platform
# D1 Gateway database. The fleet-mirror D1 binding is not in use; its active
# Turso store remains covered by export-turso.sh.
#
# The snapshot is a paginated `cf d1 query` dump produced by
# scripts/d1-cf-dump.py (cf has no `d1 export`; #35124 cluster G retired
# the wrangler invocation and its recorded exception). The database is
# resolved by name through `cf d1 list`; this script no longer reads
# the d1-gateway wrangler config.
# Arguments: none. Reject every argument before file writes or network access.
set -euo pipefail

if (($# > 0)); then
  printf 'export-d1-gateway.sh: unexpected argument: %s (usage: takes no arguments)\n' "$1" >&2
  exit 2
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CF_BIN="${CF_BIN:-cf}"
D1_DUMP_BIN="${D1_DUMP_BIN:-${SCRIPT_DIR}/d1-cf-dump.py}"
SQLITE3_BIN="${SQLITE3_BIN:-sqlite3}"
COLD_STORE_BIN="${COLD_STORE_BIN:-${SCRIPT_DIR}/../cold-store}"
PYTHON3_BIN="${PYTHON3_BIN:-python3}"

umask 077
WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/cold-store-d1-gateway.XXXXXX")"
cleanup() {
  local path
  for path in "${WORK_DIR}"/*; do
    [[ -e ${path} ]] && rm -f -- "${path}"
  done
  rmdir "${WORK_DIR}" 2>/dev/null || true
}
trap cleanup EXIT

FAILED=()

# resolve_db_id <db_name>: print the D1 database UUID for <db_name>
# from `cf d1 list` (cf resolves the account from CLOUDFLARE_API_TOKEN;
# no account id is configured here). D1_GATEWAY_DATABASE_ID overrides
# the lookup, as a test/operator seam.
resolve_db_id() {
  local db_name="$1"
  if [[ -n ${D1_GATEWAY_DATABASE_ID:-} ]]; then
    printf '%s\n' "${D1_GATEWAY_DATABASE_ID}"
    return 0
  fi
  "${CF_BIN}" d1 list | "${PYTHON3_BIN}" -c '
import json, sys
name = sys.argv[1]
for db in json.load(sys.stdin):
    if db.get("name") == name:
        print(db["uuid"])
        break
else:
    sys.exit(f"export-d1-gateway.sh: D1 database not found: {name}")
' "${db_name}"
}

export_one() {
  local db_name="$1"
  local dump_path="${WORK_DIR}/${db_name}.sql"
  local db_path="${WORK_DIR}/${db_name}.db"
  local archive_path="${WORK_DIR}/${db_name}.db.gz"
  local integrity
  local table_count
  local db_id

  echo "d1 gateway export: ${db_name}: running"
  if ! db_id="$(resolve_db_id "${db_name}")"; then
    echo "d1 gateway export: ERROR: ${db_name}: could not resolve D1 database id" >&2
    return 1
  fi
  if ! CF_BIN="${CF_BIN}" "${PYTHON3_BIN}" "${D1_DUMP_BIN}" \
      --database-id "${db_id}" --out "${dump_path}"; then
    echo "d1 gateway export: ERROR: ${db_name}: cf dump failed" >&2
    return 1
  fi
  if [[ ! -s ${dump_path} ]]; then
    echo "d1 gateway export: ERROR: ${db_name}: cf produced an empty export" >&2
    return 1
  fi
  if ! "${SQLITE3_BIN}" "${db_path}" <"${dump_path}"; then
    echo "d1 gateway export: ERROR: ${db_name}: SQL dump did not rebuild" >&2
    return 1
  fi

  integrity="$("${SQLITE3_BIN}" -readonly "${db_path}" 'PRAGMA integrity_check;')" || return 1
  if [[ ${integrity} != "ok" ]]; then
    echo "d1 gateway export: ERROR: ${db_name}: integrity_check: ${integrity}" >&2
    return 1
  fi
  table_count="$("${SQLITE3_BIN}" -readonly "${db_path}" \
    "SELECT count(*) FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%';")" || return 1
  if [[ ! ${table_count} =~ ^[1-9][0-9]*$ ]]; then
    echo "d1 gateway export: ERROR: ${db_name}: no user tables in restored export" >&2
    return 1
  fi
  local db_bytes db_sha256
  db_bytes="$(stat -c %s "${db_path}")" || return 1
  db_sha256="$(sha256sum "${db_path}")" || return 1
  db_sha256="${db_sha256%% *}"
  echo "d1 gateway export: ${db_name}: rebuilt db bytes=${db_bytes} sha256=${db_sha256}"
  if ! gzip -6 -n -c "${db_path}" >"${archive_path}"; then
    echo "d1 gateway export: ERROR: ${db_name}: compression failed" >&2
    return 1
  fi
  if ! "${COLD_STORE_BIN}" put-backup d1 "${archive_path}"; then
    echo "d1 gateway export: ERROR: ${db_name}: cold-store upload failed" >&2
    return 1
  fi
  echo "d1 gateway export: filed ${db_name} (${table_count} tables; integrity ok)"
}

for db_name in fleet-platform; do
  if ! export_one "${db_name}"; then
    FAILED+=("${db_name}")
  fi
done

if ((${#FAILED[@]})); then
  printf 'd1 gateway export: %s of 1 database(s) FAILED: %s\n' \
    "${#FAILED[@]}" "${FAILED[*]}" >&2
  exit 1
fi
echo 'd1 gateway export: all 1 database(s) filed'
