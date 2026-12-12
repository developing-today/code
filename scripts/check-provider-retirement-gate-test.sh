#!/usr/bin/env bash
# Contract tests for check-provider-retirement-gate.sh (#23808).
set -euo pipefail
script="$(cd "$(dirname "$0")" && pwd)/check-provider-retirement-gate.sh"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
printf '{"provider": {"clean": {}}}\n' >"$tmp/clean.jsonc"
printf '{"provider": {"retired-one": {}}}\n' >"$tmp/dirty.jsonc"
expect_status() {
  local want="$1" label="$2"
  shift 2
  local status=0
  "$@" >"$tmp/out" 2>&1 || status=$?
  if [[ $status -ne $want ]]; then
    cat "$tmp/out"
    echo "unexpected exit $status (want $want): $label" >&2
    exit 1
  fi
}
expect_status 0 'bare --help' bash "$script" --help
expect_status 2 '--help with junk' bash "$script" --help junk
expect_status 0 'clean provider' bash "$script" --config "$tmp/clean.jsonc" retired-one
expect_status 1 'blocked provider' bash "$script" --config "$tmp/dirty.jsonc" retired-one
# Duplicate --config must not double-count.
expect_status 1 'duplicate config' bash "$script" --config "$tmp/dirty.jsonc" --config "$tmp/dirty.jsonc" retired-one
grep -q '1 active reference' "$tmp/out"
# Explicitly-empty XDG fails closed instead of defaulting.
expect_status 2 'empty XDG_CONFIG_HOME' env XDG_CONFIG_HOME= HOME="$tmp/nohome" bash "$script" --allow-empty retired-one
grep -q 'XDG_CONFIG_HOME is explicitly empty' "$tmp/out"
echo 'check-provider-retirement-gate tests passed'
