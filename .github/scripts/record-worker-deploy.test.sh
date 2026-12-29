#!/usr/bin/env bash
# Contract tests for record-worker-deploy.sh (#24042): WORKERS_JSON
# must name the tracked registry inside the checkout. A symlinked
# path (or parent component), an absolute path, or a `..` path must
# be refused before any write — following them records the deploy
# outside the repo while the script exits 0 claiming success.
set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TMP="$(mktemp -d)"
[ -n "$TMP" ] || exit 1
trap 'rm -rf "$TMP"' EXIT
failures=0
note_fail() {
  echo "FAIL: $1" >&2
  failures=$((failures + 1))
}

mkdir -p "$TMP/repo/pm-stack/platform" "$TMP/outside"
cd "$TMP/repo" || exit 1
git init -q -b main
git config user.email test@example.invalid
git config user.name test
printf '{"workers":[{"name":"w1","deploy":"old","workflow":"x.yml","lastDeployedCommit":"0000000"}]}\n' \
  >"$TMP/outside/workers.json"
ln -s "$TMP/outside/workers.json" pm-stack/platform/workers.json
git add -A
git commit -qm init

run_record() { # extra env assignments as args
  env WORKER=w1 DEPLOYED_COMMIT=abcdef1234567 "$@" \
    bash "$SCRIPT_DIR/record-worker-deploy.sh" >/dev/null 2>&1
}

# Symlinked registry file: refused, outside file untouched, no commit.
before="$(cat "$TMP/outside/workers.json")"
if run_record; then
  note_fail "symlinked WORKERS_JSON should be refused"
else
  echo "ok - symlinked WORKERS_JSON refused"
fi
if [ "$(cat "$TMP/outside/workers.json")" != "$before" ]; then
  note_fail "symlinked WORKERS_JSON target must not be written"
else
  echo "ok - symlink target untouched"
fi

# Absolute and .. paths: refused before any write.
if run_record "WORKERS_JSON=$TMP/outside/workers.json"; then
  note_fail "absolute WORKERS_JSON should be refused"
else
  echo "ok - absolute WORKERS_JSON refused"
fi
if run_record "WORKERS_JSON=../outside/workers.json"; then
  note_fail ".. WORKERS_JSON should be refused"
else
  echo "ok - .. WORKERS_JSON refused"
fi
if [ "$(cat "$TMP/outside/workers.json")" != "$before" ]; then
  note_fail "outside file must stay untouched after refused paths"
else
  echo "ok - outside file untouched after refused paths"
fi

# Symlinked parent component: refused the same way.
rm pm-stack/platform/workers.json
rmdir pm-stack/platform
ln -s "$TMP/outside" pm-stack/platform
if run_record; then
  note_fail "symlinked parent component should be refused"
else
  echo "ok - symlinked parent component refused"
fi

# Redirected git env (#24094): GIT_DIR/GIT_WORK_TREE pointing at a
# decoy repo must not move the record commit/push off the cwd
# checkout. Real fixture: regular registry, bare origin, decoy repo.
mkdir -p "$TMP/real/pm-stack/platform" "$TMP/decoy"
printf '{"workers":[{"name":"w1","deploy":"old","workflow":"x.yml","lastDeployedCommit":"0000000"}]}\n' \
  >"$TMP/real/pm-stack/platform/workers.json"
git -C "$TMP/real" init -q -b main
git -C "$TMP/real" config user.email test@example.invalid
git -C "$TMP/real" config user.name test
git -C "$TMP/real" add -A
git -C "$TMP/real" commit -qm init
git init -q --bare -b main "$TMP/bare.git"
git -C "$TMP/real" remote add origin "$TMP/bare.git"
git -C "$TMP/real" push -q origin main
git -C "$TMP/decoy" init -q -b main
git -C "$TMP/decoy" config user.email test@example.invalid
git -C "$TMP/decoy" config user.name test
printf 'decoy\n' >"$TMP/decoy/decoy.txt"
git -C "$TMP/decoy" add -A
git -C "$TMP/decoy" commit -qm decoy
decoy_head="$(git -C "$TMP/decoy" rev-parse HEAD)"
if (cd "$TMP/real" && env WORKER=w1 DEPLOYED_COMMIT=abcdef1234567 \
  GIT_DIR="$TMP/decoy/.git" GIT_WORK_TREE="$TMP/decoy" \
  GIT_COMMON_DIR="$TMP/decoy/.git" \
  bash "$SCRIPT_DIR/record-worker-deploy.sh" >/dev/null 2>&1); then
  echo "ok - redirected GIT_DIR ignored, record succeeds in cwd checkout"
else
  note_fail "redirected GIT_DIR should be ignored, record in cwd checkout"
fi
if grep -q 'abcdef1234567' "$TMP/real/pm-stack/platform/workers.json"; then
  echo "ok - cwd registry recorded the deploy"
else
  note_fail "cwd registry should record the deploy under redirected env"
fi
if [ "$(git -C "$TMP/decoy" rev-parse HEAD)" != "$decoy_head" ] ||
  [ -e "$TMP/decoy/pm-stack/platform/workers.json" ]; then
  note_fail "decoy repo must stay untouched under redirected env"
else
  echo "ok - decoy repo untouched"
fi

# Dual-file matrix sync: non-aliased w1 and aliased mcpx -> mcpx-worker
# (including null -> SHA), keeping formatting intact in one commit.
mkdir -p "$TMP/sync/pm-stack/platform" "$TMP/sync/deploy"
cat >"$TMP/sync/pm-stack/platform/workers.json" <<'JSON'
{
  "workers": [
    {"name": "w1", "deploy": "old", "workflow": "x.yml", "lastDeployedCommit": "0000000000000000000000000000000000000000"},
    {"name": "mcpx", "deploy": "old", "workflow": "m.yml", "lastDeployedCommit": null}
  ]
}
JSON
cat >"$TMP/sync/deploy/workers-migration-matrix.json" <<'JSON'
{
  "schema": "workers-migration-matrix/v1",
  "units": [
    {
      "unit_id": "mcpx-worker",
      "last_deployed_commit": null
    },
    {
      "unit_id": "w1",
      "last_deployed_commit": "0000000000000000000000000000000000000000"
    }
  ]
}
JSON
git -C "$TMP/sync" init -q -b main
git -C "$TMP/sync" config user.email test@example.invalid
git -C "$TMP/sync" config user.name test
git -C "$TMP/sync" add -A
git -C "$TMP/sync" commit -qm init
git init -q --bare -b main "$TMP/sync-bare.git"
git -C "$TMP/sync" remote add origin "$TMP/sync-bare.git"
git -C "$TMP/sync" push -q origin main

if (cd "$TMP/sync" && env WORKER=w1 DEPLOYED_COMMIT=1111111111111111111111111111111111111111 \
  bash "$SCRIPT_DIR/record-worker-deploy.sh" >/dev/null 2>&1); then
  echo "ok - dual-file sync succeeded for w1"
else
  note_fail "dual-file sync should succeed for w1"
fi
if grep -q '"1111111111111111111111111111111111111111"' "$TMP/sync/deploy/workers-migration-matrix.json"; then
  echo "ok - matrix updated for w1"
else
  note_fail "matrix should be updated for w1"
fi
if (cd "$TMP/sync" && env WORKER=mcpx DEPLOYED_COMMIT=2222222222222222222222222222222222222222 \
  bash "$SCRIPT_DIR/record-worker-deploy.sh" >/dev/null 2>&1); then
  echo "ok - dual-file sync succeeded for aliased mcpx"
else
  note_fail "dual-file sync should succeed for aliased mcpx"
fi
if grep -q '"2222222222222222222222222222222222222222"' "$TMP/sync/deploy/workers-migration-matrix.json"; then
  echo "ok - matrix updated null->SHA for mcpx-worker"
else
  note_fail "matrix should update null->SHA for mcpx-worker"
fi
if [ "$(git -C "$TMP/sync" show --stat --pretty='' HEAD | grep -cE 'workers\.json|workers-migration-matrix\.json')" -eq 2 ]; then
  echo "ok - both files updated atomically in one commit"
else
  note_fail "both registry files should land in the same commit"
fi

# WORKERS_MATRIX_JSON traversal and symlink refusals (#24042).
printf '{"units":[]}\n' >"$TMP/outside/matrix.json"
ln -s "$TMP/outside/matrix.json" "$TMP/sync/deploy/link-matrix.json"
if (cd "$TMP/sync" && env WORKER=w1 DEPLOYED_COMMIT=3333333333333333333333333333333333333333 \
  WORKERS_MATRIX_JSON=deploy/link-matrix.json \
  bash "$SCRIPT_DIR/record-worker-deploy.sh" >/dev/null 2>&1); then
  note_fail "symlinked WORKERS_MATRIX_JSON should be refused"
else
  echo "ok - symlinked WORKERS_MATRIX_JSON refused"
fi
if (cd "$TMP/sync" && env WORKER=w1 DEPLOYED_COMMIT=3333333333333333333333333333333333333333 \
  WORKERS_MATRIX_JSON=../outside/matrix.json \
  bash "$SCRIPT_DIR/record-worker-deploy.sh" >/dev/null 2>&1); then
  note_fail ".. WORKERS_MATRIX_JSON should be refused"
else
  echo "ok - .. WORKERS_MATRIX_JSON refused"
fi
if (cd "$TMP/sync" && env WORKER=w1 DEPLOYED_COMMIT=3333333333333333333333333333333333333333 \
  WORKERS_MATRIX_JSON="$TMP/outside/matrix.json" \
  bash "$SCRIPT_DIR/record-worker-deploy.sh" >/dev/null 2>&1); then
  note_fail "absolute WORKERS_MATRIX_JSON should be refused"
else
  echo "ok - absolute WORKERS_MATRIX_JSON refused"
fi
if (cd "$TMP/sync" && env WORKER=w1 DEPLOYED_COMMIT=3333333333333333333333333333333333333333 \
  WORKERS_MATRIX_JSON=deploy/does-not-exist.json \
  bash "$SCRIPT_DIR/record-worker-deploy.sh" >/dev/null 2>&1); then
  note_fail "explicit missing WORKERS_MATRIX_JSON should be refused"
else
  echo "ok - explicit missing WORKERS_MATRIX_JSON refused"
fi

if [ "$failures" -ne 0 ]; then
  echo "record-worker-deploy.test: $failures failure(s)" >&2
  exit 1
fi
echo "record-worker-deploy.test: OK"
