#!/usr/bin/env bash
# Contract tests for check-id-pr-checks.sh (#6881): the guard passes a
# well-formed list — including one with cosmetic trailing whitespace
# or CRLF line endings — and fails with the right cause named for a
# genuine unlisted check, a genuine stale entry, and a duplicated
# entry (reported as a duplicate, never as stale). All cases run
# through the ID_FLAKE_CHECKS_FILE test hook against a fixture flake
# set of alpha/beta/gamma; no flake evaluation happens.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
GUARD="$SCRIPT_DIR/check-id-pr-checks.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

FIXTURE="$TMP/flake-checks.txt"
printf 'alpha\nbeta\ngamma\n' >"$FIXTURE"

RC=0
run_guard() { # run_guard <list-file>
  RC=0
  ID_FLAKE_CHECKS_FILE="$FIXTURE" bash "$GUARD" "$1" >"$TMP/out" 2>&1 || RC=$?
}

expect_pass() { # expect_pass <name>
  if [ "$RC" -ne 0 ]; then
    echo "FAIL: $1 should have passed the guard" >&2
    cat "$TMP/out" >&2
    exit 1
  fi
  echo "pass: $1 passes"
}

expect_fail() { # expect_fail <name>
  if [ "$RC" -eq 0 ]; then
    echo "FAIL: $1 should have failed the guard" >&2
    cat "$TMP/out" >&2
    exit 1
  fi
  echo "pass: $1 fails"
}

# 1. Control: an exact list passes, and the pass count is the number
# of distinct checks.
printf 'alpha\nbeta\ngamma\n' >"$TMP/control.txt"
run_guard "$TMP/control.txt"
expect_pass "control list"
grep -q "3 checks" "$TMP/out"
echo "pass: control pass output counts 3 distinct checks"

# 2. Genuine unlisted: gamma defined by the flake but absent from the
# list fails, naming gamma as not listed.
printf 'alpha\nbeta\n' >"$TMP/unlisted.txt"
run_guard "$TMP/unlisted.txt"
expect_fail "list missing a flake check"
grep -q "flake check 'gamma' is not in" "$TMP/out"
echo "pass: unlisted failure names gamma"

# 3. Genuine stale: delta listed but not defined by the flake fails,
# naming delta as no longer defined.
printf 'alpha\nbeta\ngamma\ndelta\n' >"$TMP/stale.txt"
run_guard "$TMP/stale.txt"
expect_fail "list with a stale entry"
grep -q "lists 'delta', which pkgs/id/flake.nix no longer defines" "$TMP/out"
echo "pass: stale failure names delta"

# 4. Duplicate: beta listed twice fails as a duplicate by name — and
# is NOT also misreported as a stale entry.
printf 'alpha\nbeta\nbeta\ngamma\n' >"$TMP/duplicate.txt"
run_guard "$TMP/duplicate.txt"
expect_fail "list with a duplicated entry"
grep -q "lists 'beta' more than once" "$TMP/out"
if grep -q "lists 'beta', which pkgs/id/flake.nix no longer defines" "$TMP/out"; then
  echo "FAIL: duplicate beta was also misreported as stale" >&2
  cat "$TMP/out" >&2
  exit 1
fi
echo "pass: duplicate failure names beta as duplicate, not stale"

# 5. Trailing/leading whitespace: cosmetic whitespace around entries
# passes, as the same well-formed set.
printf 'alpha \n  beta\n\tgamma\t\n' >"$TMP/whitespace.txt"
run_guard "$TMP/whitespace.txt"
expect_pass "list with cosmetic whitespace"
grep -q "3 checks" "$TMP/out"
echo "pass: whitespace list counts 3 distinct checks"

# 6. CRLF: a list saved with CRLF line endings passes, as the same
# well-formed set.
printf 'alpha\r\nbeta\r\ngamma\r\n' >"$TMP/crlf.txt"
run_guard "$TMP/crlf.txt"
expect_pass "list with CRLF line endings"
grep -q "3 checks" "$TMP/out"
echo "pass: CRLF list counts 3 distinct checks"

# 7. Argument contract (#23721): extra/empty/non-regular list-file and a
# non-regular ID_FLAKE_CHECKS_FILE are usage errors (exit 2), never a
# silent default or a FIFO hang.
run_guard_args() {
  RC=0
  ID_FLAKE_CHECKS_FILE="$FIXTURE" bash "$GUARD" "$@" >"$TMP/out" 2>&1 || RC=$?
}
run_guard_args "$TMP/control.txt" extra
[ "$RC" -eq 2 ] || {
  echo "FAIL: extra arg exit $RC" >&2
  exit 1
}
run_guard_args ""
[ "$RC" -eq 2 ] || {
  echo "FAIL: empty arg exit $RC" >&2
  exit 1
}
run_guard_args "$TMP"
[ "$RC" -eq 2 ] || {
  echo "FAIL: directory list exit $RC" >&2
  exit 1
}
mkfifo "$TMP/list.fifo"
run_guard_args "$TMP/list.fifo"
[ "$RC" -eq 2 ] || {
  echo "FAIL: FIFO list exit $RC" >&2
  exit 1
}
RC=0
ID_FLAKE_CHECKS_FILE="$TMP/list.fifo" bash "$GUARD" "$TMP/control.txt" >"$TMP/out" 2>&1 || RC=$?
[ "$RC" -eq 2 ] || {
  echo "FAIL: FIFO fixture exit $RC" >&2
  exit 1
}
echo "pass: bad arguments refused with exit 2"

# 8. Vacuous pass (#23747): empty flake set + empty list, and
# only-excluded flake set + empty list, must fail — never certify a
# zero-check PR gate.
: >"$TMP/empty.txt"
RC=0
ID_FLAKE_CHECKS_FILE="$TMP/empty.txt" bash "$GUARD" "$TMP/empty.txt" >"$TMP/out" 2>&1 || RC=$?
[ "$RC" -ne 0 ] || {
  echo "FAIL: empty/empty passed vacuously" >&2
  exit 1
}
grep -q "empty PR gate" "$TMP/out"
printf 'default\ntest\n' >"$TMP/only-excluded.txt"
RC=0
ID_FLAKE_CHECKS_FILE="$TMP/only-excluded.txt" bash "$GUARD" "$TMP/empty.txt" >"$TMP/out" 2>&1 || RC=$?
[ "$RC" -ne 0 ] || {
  echo "FAIL: only-excluded/empty passed vacuously" >&2
  exit 1
}
echo "pass: vacuous empty gate refused"

# 9. Empty seam env (#23843): set-but-empty ID_FLAKE_CHECKS_FILE is a
# usage error (exit 2), never a fallthrough to live flake evaluation.
RC=0
ID_FLAKE_CHECKS_FILE='' bash "$GUARD" "$TMP/control.txt" >"$TMP/out" 2>&1 || RC=$?
[ "$RC" -eq 2 ] || {
  echo "FAIL: empty ID_FLAKE_CHECKS_FILE exit $RC" >&2
  cat "$TMP/out" >&2
  exit 1
}
grep -q "ID_FLAKE_CHECKS_FILE '' is not a regular file" "$TMP/out"
echo "pass: empty ID_FLAKE_CHECKS_FILE refused with exit 2"

# 9b. Newline-forging (#24237): a newline-bearing ID_FLAKE_CHECKS_FILE
# must be %q-quoted, never echoed raw where it would forge an
# ::error:: workflow-command line.
RC=0
ID_FLAKE_CHECKS_FILE=$'x\n::error::FORGED' bash "$GUARD" "$TMP/control.txt" >"$TMP/out" 2>&1 || RC=$?
[ "$RC" -eq 2 ] || {
  echo "FAIL: newline ID_FLAKE_CHECKS_FILE exit $RC" >&2
  cat "$TMP/out" >&2
  exit 1
}
if grep -qx '::error::FORGED' "$TMP/out"; then
  echo "FAIL: newline-bearing ID_FLAKE_CHECKS_FILE forged a log line" >&2
  cat "$TMP/out" >&2
  exit 1
fi
echo "pass: newline-bearing ID_FLAKE_CHECKS_FILE cannot forge log lines"

# 10. Symlink anchor (#23948): invoking a symlinked copy with no
# list-file must read the script tree's id-pr-checks.txt, not the
# decoy tree's (which lists only alpha and would fail as unlisted).
mkdir -p "$TMP/real/.github/scripts" "$TMP/decoy/.github/scripts"
cp "$GUARD" "$TMP/real/.github/scripts/check-id-pr-checks.sh"
printf 'alpha\nbeta\ngamma\n' >"$TMP/real/.github/scripts/id-pr-checks.txt"
printf 'alpha\n' >"$TMP/decoy/.github/scripts/id-pr-checks.txt"
ln -s "$TMP/real/.github/scripts/check-id-pr-checks.sh" "$TMP/decoy/.github/scripts/check-id-pr-checks.sh"
RC=0
ID_FLAKE_CHECKS_FILE="$FIXTURE" bash "$TMP/decoy/.github/scripts/check-id-pr-checks.sh" >"$TMP/out" 2>&1 || RC=$?
[ "$RC" -eq 0 ] || {
  echo "FAIL: symlinked invocation should check the script tree, exit $RC" >&2
  cat "$TMP/out" >&2
  exit 1
}
grep -q "3 checks" "$TMP/out"
echo "pass: symlinked invocation checks the script tree, not the decoy tree"

# 11. Oracle: only the default checks assignment supplies the nightly
# matrix. An unrelated quoted reference cannot rescue a removed entry.
mkdir -p "$TMP/real/.github/workflows" "$TMP/bin"
nightly="$TMP/real/.github/workflows/id-e2e-nightly.yml"
cp "$SCRIPT_DIR/../workflows/id-e2e-nightly.yml" "$nightly"
cat >"$TMP/bin/nix" <<'SH'
#!/usr/bin/env bash
printf '%s\n' alpha beta gamma test-e2e planted-bug-check nixos-serve \
  nixos-world-host nixos-e2e nixos-playwright-e2e-chromium \
  nixos-playwright-e2e-firefox nixos-integration
SH
chmod +x "$TMP/bin/nix"
run_nightly_guard() {
  RC=0
  env -u ID_FLAKE_CHECKS_FILE PATH="$TMP/bin:$PATH" bash "$TMP/real/.github/scripts/check-id-pr-checks.sh" >"$TMP/out" 2>&1 || RC=$?
}
run_nightly_guard
expect_pass "default nightly matrix"
grep -q "Heavy check coverage OK (8 checks)" "$TMP/out"
cp "$nightly" "$TMP/original.yml"
sed -i '/^[[:space:]]*checks=/s/"test-e2e",//' "$nightly"
echo '# "test-e2e" is mentioned only in a comment' >>"$nightly"
run_nightly_guard
expect_fail "missing check with decoy reference"
grep -Fq "missing=['test-e2e']" "$TMP/out"
sed '/^[[:space:]]*checks=/s/"test-e2e"/"test-e2e","test-e2e"/' "$TMP/original.yml" >"$nightly"
run_nightly_guard
expect_fail "duplicated nightly check"
grep -q "duplicate default nightly checks" "$TMP/out"
sed '/^[[:space:]]*checks=/s/"test-e2e"/"test-e2e","bogus"/' "$TMP/original.yml" >"$nightly"
run_nightly_guard
expect_fail "unexpected nightly check"
grep -Fq "unexpected=['bogus']" "$TMP/out"

echo "check-id-pr-checks.test.sh: all contract tests passed"
