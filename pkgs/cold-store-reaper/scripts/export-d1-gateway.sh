#!/usr/bin/env bash
# export-d1-gateway.sh — cold-store snapshot of the active fleet-platform
# D1 Gateway database. The fleet-mirror D1 binding is not in use; its active
# Turso store remains covered by export-turso.sh.
# Arguments: none. Reject every argument before file writes or network access.
set -euo pipefail

if (($# > 0)); then
  printf 'export-d1-gateway.sh: unexpected argument: %s (usage: takes no arguments)\n' "$1" >&2
  exit 2
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "${SCRIPT_DIR}/../../.." && pwd)"
WORKER_DIR="${PROJECT_ROOT}/pkgs/d1-gateway/worker"
WRANGLER_CONFIG="${D1_GATEWAY_CONFIG:-${WORKER_DIR}/wrangler.jsonc}"
WRANGLER_BIN="${WRANGLER_BIN:-wrangler}"
SQLITE3_BIN="${SQLITE3_BIN:-sqlite3}"
COLD_STORE_BIN="${COLD_STORE_BIN:-${SCRIPT_DIR}/../cold-store}"

if [[ ! -f ${WRANGLER_CONFIG} ]]; then
  echo "export-d1-gateway.sh: Wrangler config not found: ${WRANGLER_CONFIG}" >&2
  exit 1
fi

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

export_one() {
  local db_name="$1"
  local dump_path="${WORK_DIR}/${db_name}.sql"
  local db_path="${WORK_DIR}/${db_name}.db"
  local archive_path="${WORK_DIR}/${db_name}.db.gz"
  local integrity
  local table_count

  echo "d1 gateway export: ${db_name}: running"
  if ! (
    cd "${WORKER_DIR}"
    "${WRANGLER_BIN}" d1 export "${db_name}" \
      --remote \
      --skip-confirmation \
      --output "${dump_path}" \
      --config "${WRANGLER_CONFIG}"
  ); then
    echo "d1 gateway export: ERROR: ${db_name}: Wrangler export failed" >&2
    return 1
  fi
  if [[ ! -s ${dump_path} ]]; then
    echo "d1 gateway export: ERROR: ${db_name}: Wrangler produced an empty export" >&2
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
