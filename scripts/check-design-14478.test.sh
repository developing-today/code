#!/usr/bin/env bash
# Contract tests for check-design-14478.sh (#23793): refuses arguments
# and refuses to certify scope when origin/main does not resolve.
# Hermetic fixture git repos in a temp dir.
set -u

# Caller-set git redirection variables would retarget every fixture
# git call below at the caller's repository instead of the hermetic
# temp fixture (#24162, the #23879 pattern). Explicit redirected-env
# cases set GIT_DIR inline for the subprocess under test, so this
# top-level unset does not affect them.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
guard="$here/check-design-14478.sh"
tmp="$(mktemp -d)" || {
  echo "FAIL: mktemp -d failed" >&2
  exit 1
}
[[ -n $tmp && -d $tmp ]] || {
  echo "FAIL: mktemp -d returned no directory" >&2
  exit 1
}
trap 'rm -rf "$tmp"' EXIT
failures=0
check() { # name expected_rc actual_rc
  if [[ $2 -ne $3 ]]; then
    echo "FAIL: $1 (expected rc=$2, got rc=$3)" >&2
    failures=$((failures + 1))
  else
    echo "ok: $1"
  fi
}

make_fixture() { # dir
  local dir="$1"
  mkdir -p "$dir/doc" "$dir/pkgs/id/book/reference" \
    "$dir/pkgs/id/crates/id-native-shell/src" "$dir/pkgs/id/crates/id-caps/src"
  printf '%s\n' \
    'NO-GO for AI inference in v1' \
    'AI-assisted tag suggestions' \
    'Data and safety boundary' \
    'Provider-registry interface' \
    'go-no-go' '#6377' '#1061' '13741' 'No production code' \
    >"$dir/doc/2026-11-24_design_id14478_ai-tag-suggestions-v1.md"
  touch "$dir/pkgs/id/book/reference/data-stores.md" \
    "$dir/pkgs/id/ARCHITECTURE.md" \
    "$dir/pkgs/id/crates/id-native-shell/src/providers.rs" \
    "$dir/pkgs/id/crates/id-caps/src/world_caps.rs"
  git -C "$dir" init -q
  git -C "$dir" config user.email test@example.invalid
  git -C "$dir" config user.name test
  git -C "$dir" add -A
  git -C "$dir" commit -qm fixture
}
run_guard() { # dir [args...]
  local dir="$1"
  shift
  (cd "$dir" && bash "$guard" "$@")
}

# Clean fixture with origin/main at HEAD: passes.
make_fixture "$tmp/clean"
git -C "$tmp/clean" update-ref refs/remotes/origin/main HEAD
run_guard "$tmp/clean" >"$tmp/clean.out" 2>&1
check "clean fixture exits 0" 0 $?

# Any argument: usage error.
run_guard "$tmp/clean" --bogus >"$tmp/bogus.out" 2>&1
check "bogus argument exits 2" 2 $?

# No origin/main ref: refusal, and no scope PASS line.
make_fixture "$tmp/no-origin"
run_guard "$tmp/no-origin" >"$tmp/no-origin.out" 2>&1
check "missing origin/main exits 1" 1 $?
if grep -q 'PASS: diff touches only' "$tmp/no-origin.out"; then
  echo "FAIL: missing origin/main still printed the scope PASS" >&2
  failures=$((failures + 1))
else
  echo "ok: missing origin/main prints no scope PASS"
fi

# Out-of-scope committed change after origin/main: refusal.
make_fixture "$tmp/committed"
git -C "$tmp/committed" update-ref refs/remotes/origin/main HEAD
echo evil >"$tmp/committed/evil.txt"
git -C "$tmp/committed" add evil.txt
git -C "$tmp/committed" commit -qm evil
run_guard "$tmp/committed" >"$tmp/committed.out" 2>&1
check "out-of-scope commit exits 1" 1 $?

# Out-of-scope uncommitted file: refusal.
make_fixture "$tmp/working"
git -C "$tmp/working" update-ref refs/remotes/origin/main HEAD
echo evil >"$tmp/working/evil.txt"
run_guard "$tmp/working" >"$tmp/working.out" 2>&1
check "out-of-scope working file exits 1" 1 $?

# In-scope uncommitted change (the design note itself): passes.
make_fixture "$tmp/inscope"
git -C "$tmp/inscope" update-ref refs/remotes/origin/main HEAD
echo 'more design' >>"$tmp/inscope/doc/2026-11-24_design_id14478_ai-tag-suggestions-v1.md"
run_guard "$tmp/inscope" >"$tmp/inscope.out" 2>&1
check "in-scope working change exits 0" 0 $?

# Symlinked design note (#24017): test -f follows the link, so a note
# pointing outside the repo with the right phrases must be refused.
make_fixture "$tmp/linkdoc"
git -C "$tmp/linkdoc" update-ref refs/remotes/origin/main HEAD
mv "$tmp/linkdoc/doc/2026-11-24_design_id14478_ai-tag-suggestions-v1.md" "$tmp/outside-note.md"
ln -s "$tmp/outside-note.md" "$tmp/linkdoc/doc/2026-11-24_design_id14478_ai-tag-suggestions-v1.md"
run_guard "$tmp/linkdoc" >"$tmp/linkdoc.out" 2>&1
check "symlinked design note exits 1" 1 $?

# Symlinked referenced path: resolves to a regular file, still refused.
make_fixture "$tmp/linkref"
git -C "$tmp/linkref" update-ref refs/remotes/origin/main HEAD
rm "$tmp/linkref/pkgs/id/ARCHITECTURE.md"
ln -s "$tmp/outside-note.md" "$tmp/linkref/pkgs/id/ARCHITECTURE.md"
run_guard "$tmp/linkref" >"$tmp/linkref.out" 2>&1
check "symlinked referenced path exits 1" 1 $?

# Redirected git env (#24071): GIT_DIR/GIT_WORK_TREE pointing at the
# no-origin decoy must not redirect certification; cwd fixture rules.
(cd "$tmp/clean" && GIT_DIR="$tmp/no-origin/.git" GIT_WORK_TREE="$tmp/no-origin" GIT_COMMON_DIR="$tmp/no-origin/.git" bash "$guard") >"$tmp/redirect.out" 2>&1
check "redirected GIT_DIR/GIT_WORK_TREE ignored, exits 0" 0 $?

if ((failures > 0)); then
  echo "check-design-14478.test: $failures failure(s)" >&2
  exit 1
fi
echo "check-design-14478.test: all checks passed"
