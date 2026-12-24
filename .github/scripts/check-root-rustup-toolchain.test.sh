#!/usr/bin/env bash
# Contract tests for check-root-rustup-toolchain.sh.
# Invocation contract: no arguments; test fixtures are created only after parsing.
set -euo pipefail
if [ "$#" -ne 0 ]; then
  echo "usage: check-root-rustup-toolchain.test.sh" >&2
  exit 2
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CHECK="$SCRIPT_DIR/check-root-rustup-toolchain.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
FAKE_BIN="$TMP/bin"
mkdir -p "$FAKE_BIN"
cat >"$FAKE_BIN/rustup" <<'RUSTUP'
#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$*" >>"$RUSTUP_LOG"
case "$*" in
  "show active-toolchain") printf '%s\n' "$FAKE_ACTIVE_TOOLCHAIN" ;;
  show) printf '%s\n' "${FAKE_RUSTUP_SHOW:-FAKE_RUSTUP_SHOW}" ;;
  *) echo "unexpected fake rustup call: $*" >&2; exit 64 ;;
esac
RUSTUP
chmod +x "$FAKE_BIN/rustup"

failures=0
note_fail() {
  echo "FAIL: $1"
  failures=$((failures + 1))
}

make_fixture() {
  local root="$1"
  mkdir -p "$root/pkgs/id"
  cat >"$root/pkgs/id/rust-toolchain.toml" <<'TOML'
[toolchain]
channel = "1.99.1"
TOML
  ln -s pkgs/id/rust-toolchain.toml "$root/rust-toolchain.toml"
}

ROOT="$TMP/good"
make_fixture "$ROOT"
EXPECTED_SOURCE="$ROOT/pkgs/id/rust-toolchain.toml"
GOOD_ACTIVE="1.99.1-x86_64-unknown-linux-gnu (overridden by '$EXPECTED_SOURCE')"

set +e
output="$(env -u RUSTUP_TOOLCHAIN PATH="$FAKE_BIN:$PATH" RUSTUP_LOG="$TMP/good.log" \
  FAKE_ACTIVE_TOOLCHAIN="$GOOD_ACTIVE" FAKE_RUSTUP_SHOW=GOOD_RUSTUP_SHOW \
  bash "$CHECK" --root "$ROOT" 2>&1)"
rc=$?
set -e
if [ "$rc" -ne 0 ]; then
  note_fail "root TOML-selected toolchain should pass: $output"
elif [[ $output != *"active toolchain matches"* ]] || [[ $output != *"GOOD_RUSTUP_SHOW"* ]]; then
  note_fail "successful preflight should report the effective toolchain: $output"
else
  echo "ok: root TOML-selected toolchain passes and is reported"
fi

# rustup precedes the answer with `info:` notice lines when it syncs
# the channel on first use in the directory; the check must select the
# active-toolchain line, not the first token of the whole capture
# (#25915).
set +e
output="$(env -u RUSTUP_TOOLCHAIN PATH="$FAKE_BIN:$PATH" RUSTUP_LOG="$TMP/info-lines.log" \
  FAKE_ACTIVE_TOOLCHAIN="info: syncing channel updates for '1.99.1-x86_64-unknown-linux-gnu'
info: latest update on 2026-12-01, rust version 1.99.1 (000000000 2026-12-01)
$GOOD_ACTIVE" FAKE_RUSTUP_SHOW=INFO_RUSTUP_SHOW \
  bash "$CHECK" --root "$ROOT" 2>&1)"
rc=$?
set -e
if [ "$rc" -ne 0 ]; then
  note_fail "info-prefixed rustup output should pass: $output"
elif [[ $output != *"active toolchain matches"* ]]; then
  note_fail "info-prefixed rustup output should report the match: $output"
else
  echo "ok: rustup info lines before the answer are ignored"
fi

set +e
output="$(env -u RUSTUP_TOOLCHAIN PATH="$FAKE_BIN:$PATH" RUSTUP_LOG="$TMP/info-only.log" \
  FAKE_ACTIVE_TOOLCHAIN="info: syncing channel updates for '1.99.1-x86_64-unknown-linux-gnu'" \
  FAKE_RUSTUP_SHOW=INFO_ONLY_RUSTUP_SHOW bash "$CHECK" --root "$ROOT" 2>&1)"
rc=$?
set -e
if [ "$rc" -eq 0 ] || [[ $output != *"no active toolchain line"* ]] || [[ $output != *"INFO_ONLY_RUSTUP_SHOW"* ]]; then
  note_fail "output with no active toolchain line should fail closed: $output"
else
  echo "ok: missing active toolchain line fails closed"
fi

set +e
output="$(env PATH="$FAKE_BIN:$PATH" RUSTUP_LOG="$TMP/env.log" \
  RUSTUP_TOOLCHAIN=stable FAKE_ACTIVE_TOOLCHAIN="$GOOD_ACTIVE" \
  FAKE_RUSTUP_SHOW=ENV_RUSTUP_SHOW bash "$CHECK" --root "$ROOT" 2>&1)"
rc=$?
set -e
if [ "$rc" -eq 0 ] || [[ $output != *"RUSTUP_TOOLCHAIN must be unset"* ]] || [[ $output != *"ENV_RUSTUP_SHOW"* ]]; then
  note_fail "set RUSTUP_TOOLCHAIN should fail with rustup show diagnostics: $output"
else
  echo "ok: RUSTUP_TOOLCHAIN environment override is rejected"
fi

set +e
output="$(env PATH="$FAKE_BIN:$PATH" RUSTUP_LOG="$TMP/empty-env.log" \
  RUSTUP_TOOLCHAIN= FAKE_ACTIVE_TOOLCHAIN="$GOOD_ACTIVE" \
  FAKE_RUSTUP_SHOW=EMPTY_ENV_RUSTUP_SHOW bash "$CHECK" --root "$ROOT" 2>&1)"
rc=$?
set -e
if [ "$rc" -eq 0 ] || [[ $output != *"RUSTUP_TOOLCHAIN must be unset"* ]] || [[ $output != *"EMPTY_ENV_RUSTUP_SHOW"* ]]; then
  note_fail "empty but set RUSTUP_TOOLCHAIN should fail with rustup show diagnostics: $output"
else
  echo "ok: empty-but-set RUSTUP_TOOLCHAIN is rejected"
fi

set +e
output="$(env -u RUSTUP_TOOLCHAIN PATH="$FAKE_BIN:$PATH" RUSTUP_LOG="$TMP/override.log" \
  FAKE_ACTIVE_TOOLCHAIN="1.99.1-x86_64-unknown-linux-gnu (directory override for '$ROOT/pkgs/id')" \
  FAKE_RUSTUP_SHOW=OVERRIDE_RUSTUP_SHOW bash "$CHECK" --root "$ROOT" 2>&1)"
rc=$?
set -e
if [ "$rc" -eq 0 ] || [[ $output != *"directory override is active"* ]] || [[ $output != *"OVERRIDE_RUSTUP_SHOW"* ]]; then
  note_fail "stale directory override should fail with rustup show diagnostics: $output"
else
  echo "ok: stale rustup directory override is rejected"
fi

set +e
output="$(env -u RUSTUP_TOOLCHAIN PATH="$FAKE_BIN:$PATH" RUSTUP_LOG="$TMP/drift.log" \
  FAKE_ACTIVE_TOOLCHAIN="nightly-2026-11-08-x86_64-unknown-linux-gnu (overridden by '$EXPECTED_SOURCE')" \
  FAKE_RUSTUP_SHOW=DRIFT_RUSTUP_SHOW bash "$CHECK" --root "$ROOT" 2>&1)"
rc=$?
set -e
if [ "$rc" -eq 0 ] || [[ $output != *"differs from TOML channel"* ]] || [[ $output != *"DRIFT_RUSTUP_SHOW"* ]]; then
  note_fail "toolchain drift should fail with rustup show diagnostics: $output"
else
  echo "ok: effective toolchain drift from the TOML pin is rejected"
fi

WRONG_ROOT="$TMP/wrong-root"
make_fixture "$WRONG_ROOT"
printf '[toolchain]\nchannel = "nightly"\n' >"$WRONG_ROOT/other-toolchain.toml"
ln -sfn other-toolchain.toml "$WRONG_ROOT/rust-toolchain.toml"
set +e
output="$(env -u RUSTUP_TOOLCHAIN PATH="$FAKE_BIN:$PATH" RUSTUP_LOG="$TMP/root-link.log" \
  FAKE_ACTIVE_TOOLCHAIN="$GOOD_ACTIVE" FAKE_RUSTUP_SHOW=ROOT_LINK_RUSTUP_SHOW \
  bash "$CHECK" --root "$WRONG_ROOT" 2>&1)"
rc=$?
set -e
if [ "$rc" -eq 0 ] || [[ $output != *"must resolve to pkgs/id/rust-toolchain.toml"* ]] || [[ $output != *"ROOT_LINK_RUSTUP_SHOW"* ]]; then
  note_fail "wrong root toolchain link should fail with rustup show diagnostics: $output"
else
  echo "ok: incorrect root TOML link is rejected"
fi

set +e
RUSTUP_LOG="$TMP/usage.log"
export RUSTUP_LOG
PATH="$FAKE_BIN:$PATH" bash "$CHECK" --root "$ROOT" --unexpected >/dev/null 2>&1
rc=$?
set -e
if [ "$rc" -ne 2 ] || [ -e "$TMP/usage.log" ]; then
  note_fail "unknown arguments must exit 2 before invoking rustup (rc=$rc)"
else
  echo "ok: unknown arguments are refused before subprocesses"
fi

if [ "$failures" -ne 0 ]; then
  echo "check-root-rustup-toolchain.test: $failures failure(s)"
  exit 1
fi
echo "check-root-rustup-toolchain.test: OK"
