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
# Symlink anchor (#23949): invoking a symlinked copy with no --config
# must search the script tree's .opencode config (dirty here), not the
# decoy tree's (clean).
mkdir -p "$tmp/real/scripts" "$tmp/real/.opencode" "$tmp/decoy/scripts" "$tmp/decoy/.opencode"
cp "$script" "$tmp/real/scripts/check-provider-retirement-gate.sh"
cp "$tmp/dirty.jsonc" "$tmp/real/.opencode/opencode.jsonc"
cp "$tmp/clean.jsonc" "$tmp/decoy/.opencode/opencode.jsonc"
ln -s "$tmp/real/scripts/check-provider-retirement-gate.sh" "$tmp/decoy/scripts/check-provider-retirement-gate.sh"
expect_status 1 'symlinked invocation searches the script tree, not the decoy tree' \
  env HOME="$tmp/nohome" XDG_CONFIG_HOME="$tmp/xdg-config" XDG_DATA_HOME="$tmp/xdg-data" XDG_STATE_HOME="$tmp/xdg-state" \
  bash "$tmp/decoy/scripts/check-provider-retirement-gate.sh" retired-one
# Empty mktemp result must fail by name, closed (#24109): a shim
# that prints nothing (quota-style failure) must not be redirected
# through as an empty path.
mkdir -p "$tmp/shims"
printf '#!/bin/sh\nexit 0\n' >"$tmp/shims/mktemp"
chmod +x "$tmp/shims/mktemp"
expect_status 2 'empty mktemp (stripped)' env PATH="$tmp/shims:$PATH" bash "$script" --config "$tmp/clean.jsonc" retired-one
grep -q 'mktemp failed creating the stripped-config temp file' "$tmp/out"
# Second mktemp empty: first delegates to the real mktemp.
real_mktemp="$(command -v mktemp)"
cat >"$tmp/shims/mktemp" <<SHIM
#!/bin/sh
count=0
[ -f "$tmp/mktemp-count" ] && count=\$(cat "$tmp/mktemp-count")
count=\$((count + 1))
printf '%s' "\$count" >"$tmp/mktemp-count"
if [ "\$count" -eq 1 ]; then exec "$real_mktemp" "\$@"; fi
exit 0
SHIM
chmod +x "$tmp/shims/mktemp"
expect_status 2 'empty mktemp (filtered)' env PATH="$tmp/shims:$PATH" bash "$script" --config "$tmp/clean.jsonc" retired-one
grep -q 'mktemp failed creating the filtered-config temp file' "$tmp/out"
echo 'check-provider-retirement-gate tests passed'
