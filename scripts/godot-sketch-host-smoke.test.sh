#!/usr/bin/env bash
# Regression tests for #23927: godot-sketch-host-smoke trusted a
# padded/relative TMPDIR and a padded roc-version pin, failing as an
# obscure mktemp error / curl 404 instead of a named error.
#
# Oracle: malformed TMPDIR and malformed roc pin each exit 1 with the
# named diagnostic, before any network access (curl is stubbed).
set -u

# Caller-set git redirection variables would retarget every fixture
# git call below at the caller's repository instead of the hermetic
# temp fixture (#24162, the #23879 pattern). Explicit redirected-env
# cases set GIT_DIR inline for the subprocess under test, so this
# top-level unset does not affect them.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
work="$(mktemp -d "${TMPDIR:-/tmp}/godot-smoke-test.XXXXXXXX")"
if [[ -z $work || ! -d $work ]]; then
  echo "FAIL: mktemp did not create a work directory" >&2
  exit 1
fi
trap 'rm -rf "$work"' EXIT
fail=0

# Fake repo root: the smoke script resolves roc-version from
# `git rev-parse --show-toplevel`.
repo="$work/repo"
mkdir -p "$repo/scripts" "$repo/pkgs/id/nix" "$work/stubs"
cp "$script_dir/godot-sketch-host-smoke.sh" "$repo/scripts/"
git -C "$repo" init -q
for tool in nix bun curl; do
  printf '#!/bin/sh\nexit 0\n' >"$work/stubs/$tool"
  chmod +x "$work/stubs/$tool"
done
printf 'nightly-2026-10-04-130536d\n' >"$repo/pkgs/id/nix/roc-version"

run_smoke() {
  (cd "$repo" && PATH="$work/stubs:$PATH" TMPDIR="$1" "${BASH:-bash}" scripts/godot-sketch-host-smoke.sh 2>&1)
}

for bad_tmpdir in ' /tmp ' 'relative-tmp' '/nonexistent-be822-dir'; do
  out="$(run_smoke "$bad_tmpdir")"
  code=$?
  if [[ $code -ne 1 || $out != *"TMPDIR must be an absolute existing directory"* ]]; then
    echo "FAIL: TMPDIR='$bad_tmpdir' exit=$code out=$out" >&2
    fail=1
  fi
done

for bad_pin in ' nightly-2026-10-04 ' '' 'garbage'; do
  # A padded pin is trimmed and accepted by design; only shapes that
  # remain malformed after trimming must fail. Whitespace inside the
  # tag is removed by the trim, so use truly malformed shapes here.
  printf '%s\n' "$bad_pin" >"$repo/pkgs/id/nix/roc-version"
  out="$(run_smoke "$work")"
  code=$?
  if [[ $bad_pin == ' nightly-2026-10-04 ' ]]; then
    # Trimmed pin is well-formed: the run proceeds past pin validation
    # (and fails later against the stubs), never with the pin error.
    if [[ $out == *"malformed roc-version pin"* ]]; then
      echo "FAIL: padded-but-valid pin rejected: $out" >&2
      fail=1
    fi
  elif [[ $code -ne 1 || $out != *"malformed roc-version pin"* ]]; then
    echo "FAIL: pin='$bad_pin' exit=$code out=$out" >&2
    fail=1
  fi
done

# Oracle: a fixed-output build failure must stop the run without a fallback.
printf 'nightly-fixture\n' >"$repo/pkgs/id/nix/roc-version"
printf '#!/bin/sh\nexit 42\n' >"$work/stubs/nix"
out="$(run_smoke "$work")"
code=$?
if [[ $code -ne 1 || $out != *"pinned Roc and Zig toolchain build failed"* ]]; then
  echo "FAIL: failed toolchain build exit=$code out=$out" >&2
  fail=1
fi

# Oracle: require the repo package and reject a runnable, wrong-version Roc
# before it can be used to build the Sketch module.
mkdir -p "$work/tools/bin"
export GODOT_TEST_TOOLS="$work/tools"
cat >"$work/stubs/nix" <<'SH'
#!/bin/sh
case "$*" in
  *"pkgs.callPackage ./pkgs/id/nix/roc.nix"*) printf '%s\n' "$GODOT_TEST_TOOLS" ;;
  *) exit 42 ;;
esac
SH
printf '#!/bin/sh\necho "Roc compiler version nightly-wrong"\n' >"$work/tools/bin/roc"
printf '#!/bin/sh\nexit 43\n' >"$work/tools/bin/zig"
chmod +x "$work/tools/bin/roc" "$work/tools/bin/zig"
out="$(run_smoke "$work")"
code=$?
if [[ $code -ne 1 || $out != *"expected pinned Roc nightly-fixture, got Roc compiler version nightly-wrong"* ]]; then
  echo "FAIL: mismatched Roc exit=$code out=$out" >&2
  fail=1
fi

# Inherited git redirection must not retarget repo_root (#24108):
# the real repo's pin is malformed, the decoy's is valid; with
# GIT_DIR/GIT_WORK_TREE leaked at the decoy, the run must still read
# the real repo's pin and fail with the named pin error.
decoy="$work/decoy"
mkdir -p "$decoy/pkgs/id/nix"
git -C "$decoy" init -q
printf 'nightly-2026-10-04-130536d\n' >"$decoy/pkgs/id/nix/roc-version"
printf 'garbage\n' >"$repo/pkgs/id/nix/roc-version"
out="$(cd "$repo" && PATH="$work/stubs:$PATH" TMPDIR="$work" GIT_DIR="$decoy/.git" GIT_WORK_TREE="$decoy" "${BASH:-bash}" scripts/godot-sketch-host-smoke.sh 2>&1)"
code=$?
if [[ $code -ne 1 || $out != *"malformed roc-version pin"* ]]; then
  echo "FAIL: GIT_DIR-redirected run exit=$code out=$out" >&2
  fail=1
fi

if [[ $fail -eq 0 ]]; then
  echo "godot-sketch-host-smoke.test.sh: all checks passed"
fi
exit "$fail"
