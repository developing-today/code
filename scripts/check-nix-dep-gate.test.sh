#!/usr/bin/env bash
# Contract test: whole command line is accounted for before any diff.
set -uo pipefail

# Caller-set git redirection variables would retarget every fixture
# git call below at the caller's repository instead of the hermetic
# temp fixture (#24162, the #23879 pattern). Explicit redirected-env
# cases set GIT_DIR inline for the subprocess under test, so this
# top-level unset does not affect them.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR
dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
fail=0
expect() { # $1 label, $2 want-exit, rest args
  label="$1"
  want="$2"
  shift 2
  bash "$dir/check-nix-dep-gate.sh" "$@" >/dev/null 2>&1
  got=$?
  if [[ $got -ne $want ]]; then
    echo "FAIL: $label want exit $want got $got" >&2
    fail=1
  else
    echo "ok - $label"
  fi
}
expect 'help alone' 0 --help
expect 'help with bogus' 2 --help --bogus
expect 'list alone' 0 --list
expect 'list with base' 2 --list --base whatever
expect 'duplicate base' 2 --base a --base b
expect 'duplicate head equals form' 2 --head=a --head=b
expect 'duplicate repo mixed forms' 2 --repo /tmp --repo=/tmp
expect 'option-like base value' 2 --base --head
expect 'option-like repo value' 2 --repo=--bogus
expect 'unknown option' 2 --bogus
expect 'padded base value' 2 --base=' main'
expect 'newline base value' 2 --base="$(printf 'x\n::error::FORGED')"

# Fixture repo (#23878): rename evasion, comment-only companion,
# hash-refresh companion, GIT_DIR redirect.
tmp="$(mktemp -d)"
[ -n "$tmp" ] || exit 1
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/repo/pkgs/mcpx" "$tmp/repo/pkgs/id"
git -C "$tmp/repo" init -q
git -C "$tmp/repo" config user.email test@example.invalid
git -C "$tmp/repo" config user.name test
printf 'module x\n' >"$tmp/repo/pkgs/mcpx/go.mod"
printf '{ vendorHash = "sha256-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa="; }\n' \
  >"$tmp/repo/pkgs/mcpx/package.nix"
printf '{ inputs = {}; }\n' >"$tmp/repo/pkgs/id/flake.nix"
printf '{}\n' >"$tmp/repo/pkgs/id/flake.lock"
git -C "$tmp/repo" add -A
git -C "$tmp/repo" commit -qm base
base_sha="$(git -C "$tmp/repo" rev-parse HEAD)"
gate() { bash "$dir/check-nix-dep-gate.sh" --repo "$tmp/repo" --base "$base_sha" --head HEAD >/dev/null 2>&1; }
check_gate() { # label want
  gate
  got=$?
  if [[ $got -ne $2 ]]; then
    echo "FAIL: $1 want $2 got $got" >&2
    fail=1
  else echo "ok - $1"; fi
}
git -C "$tmp/repo" mv pkgs/mcpx/go.mod pkgs/mcpx/go.mod.bak
git -C "$tmp/repo" commit -qm rename
check_gate 'renamed-away input is stale' 1
git -C "$tmp/repo" reset -q --hard "$base_sha"
printf 'module x // bump\n' >"$tmp/repo/pkgs/mcpx/go.mod"
printf '# comment only\n{ vendorHash = "sha256-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa="; }\n' \
  >"$tmp/repo/pkgs/mcpx/package.nix"
git -C "$tmp/repo" add -A
git -C "$tmp/repo" commit -qm comment-companion
check_gate 'comment-only companion is stale' 1
printf '{ vendorHash = "sha256-bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb="; }\n' \
  >"$tmp/repo/pkgs/mcpx/package.nix"
git -C "$tmp/repo" add -A
git -C "$tmp/repo" commit -qm hash-refresh
check_gate 'hash-refresh companion passes' 0
# Deleted companion (#23920): the removed hash line must not count as
# a refresh, and a deleted .lock companion is not "any change".
git -C "$tmp/repo" reset -q --hard "$base_sha"
printf 'module x // bump\n' >"$tmp/repo/pkgs/mcpx/go.mod"
git -C "$tmp/repo" rm -q pkgs/mcpx/package.nix
git -C "$tmp/repo" add -A
git -C "$tmp/repo" commit -qm deleted-companion
check_gate 'deleted package.nix companion is stale' 1
git -C "$tmp/repo" reset -q --hard "$base_sha"
printf '{ inputs = { nixpkgs.url = "github:NixOS/nixpkgs"; }; }\n' \
  >"$tmp/repo/pkgs/id/flake.nix"
git -C "$tmp/repo" rm -q pkgs/id/flake.lock
git -C "$tmp/repo" add -A
git -C "$tmp/repo" commit -qm deleted-lock-companion
check_gate 'deleted flake.lock companion is stale' 1
# Comment-spelled hash and deleted hash (#24043): neither refreshes
# the pin, so both stay stale even though a hash-bearing line appears
# in the companion diff (added comment / removed pin respectively).
git -C "$tmp/repo" reset -q --hard "$base_sha"
printf 'module x // bump\n' >"$tmp/repo/pkgs/mcpx/go.mod"
printf '{ vendorHash = "sha256-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa="; }\n# vendorHash = "sha256-bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb=" (TODO)\n' \
  >"$tmp/repo/pkgs/mcpx/package.nix"
git -C "$tmp/repo" add -A
git -C "$tmp/repo" commit -qm comment-hash-companion
check_gate 'comment-spelled hash companion is stale' 1
printf '{ }\n' >"$tmp/repo/pkgs/mcpx/package.nix"
git -C "$tmp/repo" add -A
git -C "$tmp/repo" commit -qm deleted-hash-companion
check_gate 'deleted hash line companion is stale' 1
git -C "$tmp/repo" reset -q --hard "$base_sha"
mkdir -p "$tmp/clean"
git -C "$tmp/clean" init -q
git -C "$tmp/clean" config user.email test@example.invalid
git -C "$tmp/clean" config user.name test
echo x >"$tmp/clean/f"
git -C "$tmp/clean" add f
git -C "$tmp/clean" commit -qm clean
GIT_DIR="$tmp/repo/.git" bash "$dir/check-nix-dep-gate.sh" \
  --repo "$tmp/clean" --base HEAD --head HEAD >/dev/null 2>&1
got=$?
if [[ $got -ne 0 ]]; then
  echo "FAIL: GIT_DIR redirect must not change the named repo (got $got)" >&2
  fail=1
else
  echo "ok - GIT_DIR redirect ignored"
fi
# Symlink anchor (#23949): invoking a symlinked copy with no --repo
# must diff the script's own repo, not the decoy tree (not a repo).
mkdir -p "$tmp/repo/scripts" "$tmp/decoy/scripts"
cp "$dir/check-nix-dep-gate.sh" "$tmp/repo/scripts/"
ln -s "$tmp/repo/scripts/check-nix-dep-gate.sh" "$tmp/decoy/scripts/check-nix-dep-gate.sh"
bash "$tmp/decoy/scripts/check-nix-dep-gate.sh" --base HEAD --head HEAD >/dev/null 2>&1
got=$?
if [[ $got -ne 0 ]]; then
  echo "FAIL: symlinked invocation must use the script repo (got $got)" >&2
  fail=1
else
  echo "ok - symlinked invocation uses the script repo, not the decoy tree"
fi
exit "$fail"
