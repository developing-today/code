#!/usr/bin/env bash
# nightly-from-main.sh — run the cold-store nightly script from a private
# deployment checkout refreshed from origin/main, never from the shared
# mutable development checkout. The scheduler wrapper supplies credentials
# to this launcher as before; this script stores and echoes no secrets.
#
# Environment:
#   COLD_STORE_CLONE   optional source clone with an origin remote
#                      (default: ~/git/code)
#   COLD_STORE_RUN_DIR optional dedicated checkout (default:
#                      ~/.cache/cold-store-nightly/main)
#   GIT_BIN            optional git executable (default: git)
#
# Arguments: none. Reject every argument before subprocesses, locks,
# directory creation, network access, or file writes.
set -euo pipefail

if (($# > 0)); then
  printf 'nightly-from-main.sh: unexpected argument: %s (usage: takes no arguments)\n' "$1" >&2
  exit 2
fi

GIT="${GIT_BIN:-git}"
CLONE="${COLD_STORE_CLONE:-${HOME}/git/code}"
RUN_DIR="${COLD_STORE_RUN_DIR:-${HOME}/.cache/cold-store-nightly/main}"

if [[ ! -d ${CLONE}/.git ]]; then
  echo "nightly-from-main.sh: source clone not found: ${CLONE}" >&2
  exit 1
fi

REMOTE="$(${GIT} -C "${CLONE}" remote get-url origin)" || {
  echo 'nightly-from-main.sh: cannot read the origin remote from the source clone (origin/main unavailable)' >&2
  exit 1
}
if [[ -z ${REMOTE} ]]; then
  echo 'nightly-from-main.sh: origin remote is empty' >&2
  exit 1
fi

PARENT="$(dirname "${RUN_DIR}")"
mkdir -p "${PARENT}"
LOCK="${PARENT}/.nightly-from-main.lock"
exec 9>"${LOCK}"
if ! flock -n 9; then
  echo "nightly-from-main.sh: another run owns ${RUN_DIR}" >&2
  exit 1
fi

if [[ ! -d ${RUN_DIR}/.git ]]; then
  if [[ -e ${RUN_DIR} ]]; then
    echo "nightly-from-main.sh: run path exists but is not a git checkout: ${RUN_DIR}" >&2
    exit 1
  fi
  "${GIT}" clone --depth 1 --no-checkout --branch main "${REMOTE}" "${RUN_DIR}"
fi

if ! "${GIT}" -C "${RUN_DIR}" fetch --quiet origin main; then
  echo 'nightly-from-main.sh: failed to fetch origin/main; refusing stale fallback' >&2
  exit 1
fi
if ! "${GIT}" -C "${RUN_DIR}" checkout --quiet --detach --force FETCH_HEAD; then
  echo 'nightly-from-main.sh: failed to check out fetched origin/main' >&2
  exit 1
fi
SCRIPT="${RUN_DIR}/pkgs/cold-store-reaper/scripts/nightly-backup.sh"
if [[ ! -x ${SCRIPT} ]]; then
  echo "nightly-from-main.sh: nightly script missing or not executable at origin/main: ${SCRIPT}" >&2
  exit 1
fi
export COLD_STORE_BIN="${COLD_STORE_BIN:-}"
if [[ ${TURSO_BACKUP_REUSE_UNCHANGED:-0} == 1 ]]; then
  # References require the writer, reader and pruner from the same
  # refreshed checkout. Never pick a stale external or untracked binary,
  # even if it happens to be executable. Refuse incompatible rollback.
  PINNED_BIN="${RUN_DIR}/pkgs/cold-store-reaper/cold-store"
  if [[ -n ${COLD_STORE_BIN} && ${COLD_STORE_BIN} != "${PINNED_BIN}" ]]; then
    echo 'nightly-from-main.sh: reference mode requires the refreshed checkout cold-store executable' >&2
    exit 1
  fi
  if ! "${GIT}" -C "${RUN_DIR}" ls-files --error-unmatch pkgs/cold-store-reaper/cold-store pkgs/cold-store-reaper/cold_store.py pkgs/cold-store-reaper/scripts/export-turso.sh >/dev/null 2>&1 ||
    [[ ! -x ${PINNED_BIN} ]] ||
    ! grep -Fq -- 'cold_store_ref_v' "${RUN_DIR}/pkgs/cold-store-reaper/cold_store.py" ||
    ! grep -Fq -- 'TURSO_BACKUP_REUSE_UNCHANGED' "${RUN_DIR}/pkgs/cold-store-reaper/scripts/export-turso.sh"; then
    echo 'nightly-from-main.sh: reference mode requires a tracked compatible writer, reader and pruner at origin/main' >&2
    exit 1
  fi
  COLD_STORE_BIN="${PINNED_BIN}"
fi
if [[ -z ${COLD_STORE_BIN} ]]; then
  # The deployment checkout is source only; cold-store is a built binary and
  # git never carries it. Prefer one built inside the deployment checkout and
  # otherwise reuse the shared clone's existing build.
  for candidate in \
    "${RUN_DIR}/pkgs/cold-store-reaper/cold-store" \
    "${CLONE}/pkgs/cold-store-reaper/cold-store"; do
    if [[ -x ${candidate} ]]; then
      COLD_STORE_BIN="${candidate}"
      break
    fi
  done
  COLD_STORE_BIN="${COLD_STORE_BIN:-${RUN_DIR}/pkgs/cold-store-reaper/cold-store}"
fi
export COLD_STORE_BIN
exec bash "${SCRIPT}"
