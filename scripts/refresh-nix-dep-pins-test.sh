#!/usr/bin/env bash
# Contract tests for refresh-nix-dep-pins.sh argument handling (#23810).
set -euo pipefail

# Caller-set git redirection variables would retarget every fixture
# git call below at the caller's repository instead of the hermetic
# temp fixture (#24162, the #23879 pattern). Explicit redirected-env
# cases set GIT_DIR inline for the subprocess under test, so this
# top-level unset does not affect them.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR
source_dir="$(cd "$(dirname "$0")" && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/repo/scripts"
cp "$source_dir/refresh-nix-dep-pins.sh" "$tmp/repo/scripts/"
# Stub gate: --list emits one coverage row.
cat >"$tmp/repo/scripts/check-nix-dep-gate.sh" <<'STUB'
#!/usr/bin/env bash
if [[ ${1:-} == --list ]]; then
  echo 'dir|inputs|companion'
  echo 'pkgs/grok-cli|package.json package-lock.json|pkgs/grok-cli/default.nix'
  exit 0
fi
exit 0
STUB
chmod +x "$tmp/repo/scripts/check-nix-dep-gate.sh"
script="$tmp/repo/scripts/refresh-nix-dep-pins.sh"
expect_status() {
  local want="$1" label="$2"
  shift 2
  local status=0
  bash "$script" "$@" >"$tmp/out" 2>&1 || status=$?
  if [[ $status -ne $want ]]; then
    cat "$tmp/out"
    echo "unexpected exit $status (want $want): $label" >&2
    exit 1
  fi
}
expect_status 0 'bare --help' --help
expect_status 2 '--help with junk' --help junk
expect_status 0 '--list happy path' --list
grep -q 'pkgs/grok-cli' "$tmp/out"
expect_status 2 'duplicate --base' --list --base a --base b
expect_status 2 'duplicate --base mixed forms' --list --base=a --base b
expect_status 2 'duplicate --repo' --list --repo "$tmp/repo" --repo="$tmp/repo"
expect_status 2 'duplicate --only' --list --only pkgs/grok-cli --only=pkgs/grok-cli
expect_status 0 'single scalar options' --list --base a --head b
# Symlink anchor (#23949): invoking a symlinked copy with no --repo
# must find the gate in the script's own repo, not the decoy tree.
mkdir -p "$tmp/decoy/scripts"
ln -s "$script" "$tmp/decoy/scripts/refresh-nix-dep-pins.sh"
status=0
bash "$tmp/decoy/scripts/refresh-nix-dep-pins.sh" --list >"$tmp/out" 2>&1 || status=$?
if [[ $status -ne 0 ]] || ! grep -q 'pkgs/grok-cli' "$tmp/out"; then
  cat "$tmp/out"
  echo "symlinked invocation must use the script repo (exit $status)" >&2
  exit 1
fi
echo 'ok - symlinked invocation uses the script repo, not the decoy tree'
# Empty mktemp result in the npm rewrite must fail by name and leave
# the pin untouched (#24109).
mkdir -p "$tmp/repo/pkgs/grok-cli/pkgs/grok-cli" "$tmp/shims"
printf '{}\n' >"$tmp/repo/pkgs/grok-cli/package.json"
printf '{}\n' >"$tmp/repo/pkgs/grok-cli/package-lock.json"
companion="$tmp/repo/pkgs/grok-cli/pkgs/grok-cli/default.nix"
printf '  npmDepsHash = "sha256-BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB=";\n' >"$companion"
printf '#!/bin/sh\necho "sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="\n' >"$tmp/prefetch-stub"
printf '#!/bin/sh\nexit 0\n' >"$tmp/shims/mktemp"
chmod +x "$tmp/prefetch-stub" "$tmp/shims/mktemp"
git -C "$tmp/repo" init -q
git -C "$tmp/repo" config user.email test@example.com
git -C "$tmp/repo" config user.name test
git -C "$tmp/repo" add -A
git -C "$tmp/repo" commit -qm init
status=0
PATH="$tmp/shims:$PATH" bash "$script" --only pkgs/grok-cli --base HEAD --head HEAD \
  --prefetch-cmd "$tmp/prefetch-stub" >"$tmp/out" 2>&1 || status=$?
if [[ $status -ne 1 ]] || ! grep -q 'mktemp failed creating the rewrite temp file' "$tmp/out"; then
  cat "$tmp/out"
  echo "empty mktemp must fail by name with exit 1 (got $status)" >&2
  exit 1
fi
grep -q 'sha256-BBBB' "$companion" || {
  echo 'pin must be untouched on mktemp failure' >&2
  exit 1
}
echo 'ok - empty mktemp fails by name, pin untouched'
echo 'refresh-nix-dep-pins tests passed'
