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
note_fail() { echo "FAIL: $1" >&2; failures=$((failures + 1)); }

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

if [ "$failures" -ne 0 ]; then
  echo "record-worker-deploy.test: $failures failure(s)" >&2
  exit 1
fi
echo "record-worker-deploy.test: OK"
