#!/usr/bin/env bash
# Contract tests for the source snapshot guard (#6887).
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
CHECK="$SCRIPT_DIR/check-id-source-snapshot.sh"
TMP="$(mktemp -d)"
trap 'rm -rf -- "$TMP"' EXIT

RC=0
run_check() { # run_check [arguments...]
  RC=0
  bash "$CHECK" "$@" >"$TMP/out" 2>&1 || RC=$?
}

expect_pass() { # expect_pass <name>
  if [ "$RC" -ne 0 ]; then
    echo "FAIL: $1 should have passed" >&2
    cat "$TMP/out" >&2
    exit 1
  fi
}

expect_fail() { # expect_fail <name> <diagnostic>
  if [ "$RC" -eq 0 ]; then
    echo "FAIL: $1 should have failed" >&2
    exit 1
  fi
  if ! grep -Fq -- "$2" "$TMP/out"; then
    echo "FAIL: $1 did not name '$2'" >&2
    cat "$TMP/out" >&2
    exit 1
  fi
}

ROOT="$TMP/repo"
mkdir -p "$ROOT/pkgs/id/sub"
git -C "$ROOT" init -q
git -C "$ROOT" config user.name fixture
git -C "$ROOT" config user.email fixture@example.invalid
printf 'alpha\n' >"$ROOT/pkgs/id/a.txt"
printf 'beta\n' >"$ROOT/pkgs/id/sub/b.txt"
git -C "$ROOT" add pkgs/id
git -C "$ROOT" commit -qm fixture

# Absolute and relative root/manifest arguments produce identical bytes.
run_check snapshot "$ROOT" "$TMP/absolute.manifest"
expect_pass "absolute-root snapshot"
(
  cd "$TMP"
  bash "$CHECK" snapshot repo relative.manifest >"$TMP/relative.out" 2>&1
)
cmp "$TMP/absolute.manifest" "$TMP/relative.manifest"
[ "$(wc -l <"$TMP/absolute.manifest")" -eq 2 ]

# A clean source copy verifies, while real content drift is still named.
cp -R "$ROOT/pkgs/id" "$TMP/source"
run_check verify "$ROOT" "$TMP/absolute.manifest" "$TMP/source"
expect_pass "matching source copy"
printf 'changed\n' >"$TMP/source/a.txt"
run_check verify "$ROOT" "$TMP/absolute.manifest" "$TMP/source"
expect_fail "genuine source mismatch" "a.txt"

# Empty tracked sets are rejected in both the git and digest-tree branches.
EMPTY_GIT="$TMP/empty-git"
mkdir -p "$EMPTY_GIT/pkgs/id"
git -C "$EMPTY_GIT" init -q
run_check snapshot "$EMPTY_GIT" "$TMP/empty-git.manifest"
expect_fail "empty git manifest" "recorded no files"
[ ! -e "$TMP/empty-git.manifest" ]

EMPTY_TREE="$TMP/empty-tree"
mkdir -p "$EMPTY_TREE/pkgs/id"
run_check snapshot "$EMPTY_TREE" "$TMP/empty-tree.manifest"
expect_fail "empty digest-tree manifest" "recorded no files"
[ ! -e "$TMP/empty-tree.manifest" ]

: >"$TMP/empty.manifest"
run_check verify "$ROOT" "$TMP/empty.manifest" "$TMP/source"
expect_fail "empty verify manifest" "manifest $TMP/empty.manifest is empty"

# Missing tracked files fail with context and leave no partial manifest.
rm "$ROOT/pkgs/id/sub/b.txt"
run_check snapshot "$ROOT" "$TMP/missing.manifest"
expect_fail "missing tracked file" "tracked file missing from worktree: $ROOT/pkgs/id/sub/b.txt"
[ ! -e "$TMP/missing.manifest" ]

# Argument contract + non-regular entries (#23725).
run_check snapshot "$ROOT" "$TMP/x.manifest" extra
expect_fail "snapshot extra argument" "usage:"
run_check verify "$ROOT" "$TMP/absolute.manifest" "$TMP/source" extra
expect_fail "verify extra argument" "usage:"
printf 'alpha\n' >"$TMP/source/a.txt"
mkfifo "$TMP/source/evil-fifo"
run_check verify "$ROOT" "$TMP/absolute.manifest" "$TMP/source"
expect_fail "FIFO in source copy" "evil-fifo"
rm "$TMP/source/evil-fifo"

# Manifest target that is a directory / FIFO refuses up front (#23764):
# no silent success with the manifest dropped inside the directory.
mkdir -p "$TMP/manifest-dir"
run_check snapshot "$ROOT" "$TMP/manifest-dir"
expect_fail "directory manifest target" "not a regular file"
[ -z "$(ls -A "$TMP/manifest-dir")" ]
mkfifo "$TMP/manifest-fifo"
run_check snapshot "$ROOT" "$TMP/manifest-fifo"
expect_fail "FIFO manifest target" "not a regular file"

# Tracked file replaced by a FIFO fails named instead of hanging (#23764).
printf 'beta\n' >"$ROOT/pkgs/id/sub/b.txt"
rm "$ROOT/pkgs/id/a.txt"
mkfifo "$ROOT/pkgs/id/a.txt"
run_check snapshot "$ROOT" "$TMP/fifo-tracked.manifest"
expect_fail "FIFO tracked file" "tracked file is not a regular file: $ROOT/pkgs/id/a.txt"
[ ! -e "$TMP/fifo-tracked.manifest" ]
rm "$ROOT/pkgs/id/a.txt"
printf 'alpha\n' >"$ROOT/pkgs/id/a.txt"

# Self-verification refuses (#23946): the checkout tree (or a symlink
# to it) as the "flake source dir" would certify the checkout against
# its own snapshot and prove nothing about the build copy.
printf 'alpha\n' >"$ROOT/pkgs/id/a.txt"
printf 'beta\n' >"$ROOT/pkgs/id/sub/b.txt"
run_check snapshot "$ROOT" "$TMP/self.manifest"
expect_pass "snapshot before self-verify refusal"
run_check verify "$ROOT" "$TMP/self.manifest" "$ROOT/pkgs/id"
expect_fail "verify against the checkout tree itself" "checkout tree itself"
ln -sfn "$ROOT/pkgs/id" "$TMP/link-id"
run_check verify "$ROOT" "$TMP/self.manifest" "$TMP/link-id"
expect_fail "verify against a symlink to the checkout tree" "checkout tree itself"
run_check verify "$ROOT" "$TMP/self.manifest" "$TMP/source"
expect_pass "verify against a real separate copy still passes"

# Redirected git env (#24094): GIT_DIR/GIT_WORK_TREE pointing at a
# decoy repo with a different tracked pkgs/id set must not change
# the snapshot manifest for $ROOT.
mkdir -p "$TMP/decoy/pkgs/id"
printf 'decoy\n' >"$TMP/decoy/pkgs/id/decoy-only.txt"
git -C "$TMP/decoy" init -q
git -C "$TMP/decoy" config user.name fixture
git -C "$TMP/decoy" config user.email fixture@example.invalid
git -C "$TMP/decoy" add pkgs/id
git -C "$TMP/decoy" commit -qm decoy
RC=0
GIT_DIR="$TMP/decoy/.git" GIT_WORK_TREE="$TMP/decoy" \
  GIT_COMMON_DIR="$TMP/decoy/.git" \
  bash "$CHECK" snapshot "$ROOT" "$TMP/redirected.manifest" \
  >"$TMP/out" 2>&1 || RC=$?
expect_pass "snapshot under redirected GIT_DIR/GIT_WORK_TREE"
if ! cmp -s "$TMP/absolute.manifest" "$TMP/redirected.manifest"; then
  echo "FAIL: redirected-env snapshot manifest differs from plain snapshot" >&2
  exit 1
fi

# Newline-forging (#24237): newline-bearing root/manifest/src paths
# must be %q-quoted, never echoed raw where they would forge an
# ::error:: workflow-command line.
mkdir -p "$TMP/"$'bare\n::error::FORGED'
run_check snapshot "$TMP/"$'bare\n::error::FORGED' "$TMP/forge.manifest"
[ "$RC" -eq 2 ] || {
  echo "FAIL: newline root exit $RC" >&2
  cat "$TMP/out" >&2
  exit 1
}
if grep -qx '::error::FORGED/pkgs/id not found' "$TMP/out"; then
  echo "FAIL: newline-bearing root forged a log line" >&2
  cat "$TMP/out" >&2
  exit 1
fi
run_check verify "$ROOT" "$TMP/absolute.manifest" $'x\n::error::FORGED'
[ "$RC" -eq 2 ] || {
  echo "FAIL: newline src exit $RC" >&2
  cat "$TMP/out" >&2
  exit 1
}
if grep -qx "::error::FORGED' not found" "$TMP/out"; then
  echo "FAIL: newline-bearing src forged a log line" >&2
  cat "$TMP/out" >&2
  exit 1
fi
echo "pass: newline-bearing paths cannot forge log lines"

echo "check-id-source-snapshot.test: all contract tests passed"
