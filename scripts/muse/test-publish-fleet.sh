#!/usr/bin/env bash
# test-publish-fleet.sh — stubbed contract tests for publish-fleet.sh.
# No network, no nix build, no release: a stub git records its argv and
# an empty-exit-0 mktemp shim reproduces the #24179 failure mode.
# Oracle: this script exits 0 with every case PASS.
set -uo pipefail
# Caller-set git redirection variables would retarget the tool's git
# calls; the explicit leaked-env case below sets them inline for the
# subprocess under test, so this top-level unset does not affect it
# (#24209, the #24162 pattern).
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR

HERE="$(dirname -- "$(readlink -f -- "${BASH_SOURCE[0]}")")"
TOOL="${TOOL:-$HERE/publish-fleet.sh}"
WORK="$(mktemp -d)" || WORK=""
if [ -z "$WORK" ] || [ ! -d "$WORK" ]; then
  echo "FAIL: mktemp -d did not create a work directory" >&2
  exit 1
fi
trap 'rm -rf "$WORK"' EXIT
fails=0
note() { # note <name> <rc>
  if [ "$2" -eq 0 ]; then echo "PASS $1"; else
    echo "FAIL $1"
    fails=$((fails + 1))
  fi
}

mkdir -p "$WORK/bin" "$WORK/shims"
cat >"$WORK/bin/git" <<'SH'
#!/bin/sh
echo "git $*" >>"$GIT_LOG"
for v in GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR; do
  eval "val=\${$v-}"
  [ -z "$val" ] || echo "leaked $v" >>"$GIT_LOG"
done
case "$*" in
*rev-parse*--show-toplevel*) echo /tmp/fake-root ;;
*rev-parse*) echo 0123456789abcdef0123456789abcdef01234567 ;;
*) exit 0 ;;
esac
SH
chmod +x "$WORK/bin/git"
export GIT_LOG="$WORK/git.log"

# --- empty mktemp -d must fail by name before any worktree/build step ---
printf '#!/bin/sh\nexit 0\n' >"$WORK/shims/mktemp"
chmod +x "$WORK/shims/mktemp"
: >"$GIT_LOG"
out="$(PATH="$WORK/shims:$WORK/bin:$PATH" bash "$TOOL" 2>&1)"
rc=$?
[ "$rc" -ne 0 ]
note "empty-mktemp-exits-nonzero" $?
printf '%s' "$out" | grep -q 'mktemp -d failed creating the work directory'
note "empty-mktemp-fails-by-name" $?
if grep -q 'worktree add' "$GIT_LOG"; then rc=1; else rc=0; fi
note "empty-mktemp-no-worktree-add" $?

# --- leaked git redirection env must not reach git (#24209) ---
# All six variables point at a decoy; the empty-mktemp shim stops the
# tool before worktree/build, but only after its first git calls, so
# the stub's env record is the oracle: no "leaked" line may appear.
: >"$GIT_LOG"
out="$(GIT_DIR=/tmp/decoy/.git GIT_WORK_TREE=/tmp/decoy GIT_INDEX_FILE=/tmp/decoy/index GIT_OBJECT_DIRECTORY=/tmp/decoy/objects GIT_ALTERNATE_OBJECT_DIRECTORIES=/tmp/decoy/alt GIT_COMMON_DIR=/tmp/decoy/.git PATH="$WORK/shims:$WORK/bin:$PATH" bash "$TOOL" 2>&1)"
rc=$?
[ "$rc" -ne 0 ]
note "leaked-git-env-still-fails-by-name" $?
if grep -q '^leaked ' "$GIT_LOG"; then rc=1; else rc=0; fi
note "leaked-git-env-scrubbed-before-git" $?
grep -q 'rev-parse --show-toplevel' "$GIT_LOG"
note "leaked-git-env-git-was-called" $?

# --- argument contract holds without invoking git ---
: >"$GIT_LOG"
out="$(PATH="$WORK/bin:$PATH" bash "$TOOL" --help 2>&1)"
rc=$?
[ "$rc" -eq 0 ] && printf '%s' "$out" | grep -q 'publish-fleet'
note "help-exits-0" $?
PATH="$WORK/bin:$PATH" bash "$TOOL" --bogus >/dev/null 2>&1
[ "$?" -eq 2 ]
note "unknown-flag-is-usage-error" $?
PATH="$WORK/bin:$PATH" bash "$TOOL" --build-only >/dev/null 2>&1
[ "$?" -eq 2 ]
note "build-only-missing-dir-is-usage-error" $?
PATH="$WORK/bin:$PATH" bash "$TOOL" --from-dir >/dev/null 2>&1
[ "$?" -eq 2 ]
note "from-dir-missing-dir-is-usage-error" $?
PATH="$WORK/bin:$PATH" bash "$TOOL" --build-only "$WORK/a" --from-dir "$WORK/b" >/dev/null 2>&1
[ "$?" -eq 2 ]
note "mutually-exclusive-flags-is-usage-error" $?
PATH="$WORK/bin:$PATH" bash "$TOOL" rev1 rev2 >/dev/null 2>&1
[ "$?" -eq 2 ]
note "extra-rev-is-usage-error" $?
[ ! -s "$GIT_LOG" ]
note "argument-contract-before-git" $?

# --- --from-dir publishes pre-built assets with sha256 check and retry, without git/nix ---
mkdir -p "$WORK/prebuilt" "$WORK/ghbin"
printf 'fake-static-binary-payload\n' >"$WORK/prebuilt/fleet-x86_64-linux-musl"
GOOD_SHA="$(sha256sum "$WORK/prebuilt/fleet-x86_64-linux-musl" | awk '{print $1}')"
printf '%s  fleet-x86_64-linux-musl\n' "$GOOD_SHA" >"$WORK/prebuilt/fleet-x86_64-linux-musl.sha256"

export GH_LOG="$WORK/gh.log"
export GH_FAIL_ONCE_FILE="$WORK/gh-failed-once"
cat >"$WORK/ghbin/gh" <<'SH'
#!/bin/sh
echo "gh $*" >>"$GH_LOG"
case "$*" in
"release view"*) exit 1 ;;
"release create"*)
  if [ ! -f "$GH_FAIL_ONCE_FILE" ]; then
    : >"$GH_FAIL_ONCE_FILE"
    echo "HTTP 502: transient error" >&2
    exit 1
  fi
  exit 0
  ;;
*) exit 0 ;;
esac
SH
chmod +x "$WORK/ghbin/gh"

: >"$GIT_LOG"
: >"$GH_LOG"
rm -f "$GH_FAIL_ONCE_FILE"
REV40="abcdef0123456789abcdef0123456789abcdef01"
out="$(PUBLISH_RETRY_DELAY_SECONDS=0 PATH="$WORK/ghbin:$WORK/bin:$PATH" bash "$TOOL" --from-dir "$WORK/prebuilt" "$REV40" 2>&1)"
rc=$?
[ "$rc" -eq 0 ]
note "from-dir-publishes-with-retry-exits-0" $?
[ ! -s "$GIT_LOG" ]
note "from-dir-40hex-skips-git" $?
[ "$(grep -c '^gh release create ' "$GH_LOG")" -eq 2 ]
note "from-dir-retried-transient-gh-failure" $?
printf '%s\n' "$out" | grep -q "^tag=fleet-static-abcdef0$"
note "from-dir-prints-tag" $?
printf '%s\n' "$out" | grep -q "^sha256=$GOOD_SHA$"
note "from-dir-prints-sha256" $?

# --- --from-dir refuses corrupted sha256 before calling gh ---
printf '0000000000000000000000000000000000000000000000000000000000000000  fleet-x86_64-linux-musl\n' >"$WORK/prebuilt/fleet-x86_64-linux-musl.sha256"
: >"$GH_LOG"
out="$(PUBLISH_RETRY_DELAY_SECONDS=0 PATH="$WORK/ghbin:$WORK/bin:$PATH" bash "$TOOL" --from-dir "$WORK/prebuilt" "$REV40" 2>&1)"
rc=$?
[ "$rc" -ne 0 ]
note "from-dir-sha256-mismatch-exits-nonzero" $?
[ ! -s "$GH_LOG" ]
note "from-dir-sha256-mismatch-never-calls-gh" $?

if [ "$fails" -eq 0 ]; then
  echo "ALL PASS"
  exit 0
fi
echo "$fails case(s) FAILED"
exit 1
