#!/usr/bin/env bash
# Opt-in Fleet smoke test for the two Linux package entrypoints (#23089).
# Does not start a host, create a tag, publish a release or test non-Nix install.
set -euo pipefail

if [[ $(uname -s)-$(uname -m) != Linux-x86_64 ]]; then
  printf 'Run this Linux x86_64 package probe through Fleet.\n' >&2
  exit 1
fi
repo=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../../.." && pwd -P)
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
mkdir -- "$scratch/home" "$scratch/config" "$scratch/cache" "$scratch/data"

# Resolve each separately so the path is attributed to the intended output.
tui=$(nix build --no-link --print-out-paths "$repo#id-tui-shell")
web=$(nix build --no-link --print-out-paths "$repo#id-web")
test -x "$tui/bin/id-tui-shell"
test -x "$web/bin/id"
cd -- "$scratch"

quiet_home() {
  env -i HOME="$scratch/home" XDG_CONFIG_HOME="$scratch/config" \
    XDG_CACHE_HOME="$scratch/cache" XDG_DATA_HOME="$scratch/data" \
    PATH=/usr/bin:/bin LC_ALL=C.UTF-8 "$@"
}

quiet_home "$tui/bin/id-tui-shell" --help >"$scratch/tui.txt"
quiet_home "$web/bin/id" --help >"$scratch/web.txt"
grep -F 'Usage: id-tui-shell' "$scratch/tui.txt"
grep -F -- '--ticket-file' "$scratch/tui.txt"
grep -Eq '(^|[[:space:]])serve([[:space:]]|$)' "$scratch/web.txt"
printf 'ID_LINUX_SHELL_PACKAGE_ENTRYPOINTS_OK\n'
