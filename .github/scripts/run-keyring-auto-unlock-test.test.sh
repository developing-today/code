#!/usr/bin/env bash
# Symlink-decoy regression for run-keyring-auto-unlock-test.sh
# (#24126): invoking the runner through a symlink in a decoy tree
# must anchor ROOT to the runner's real tree, not the symlink's.
#
# The full runner needs nix + a keyring daemon, so this fixture
# pins root resolution only: the real fixture tree carries the
# required suite files, the decoy tree does not. Anchored to the
# decoy, the runner exits 1 naming a missing suite file; anchored
# correctly it passes that check and reaches the stubbed python3
# leg, which fails with a marker. Downstream commands that would
# touch the host (install/mkdir/sudo) are stubbed to no-ops.
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
runner="$script_dir/run-keyring-auto-unlock-test.sh"
[[ -f $runner ]]

tmp="$(mktemp -d)" || tmp=""
if [[ -z $tmp || ! -d $tmp ]]; then
  echo "run-keyring-auto-unlock-test.test: mktemp -d failed" >&2
  exit 1
fi
trap 'rm -rf "$tmp"' EXIT

real="$tmp/real"
decoy="$tmp/decoy"
mkdir -p "$real/.github/scripts" \
  "$real/nixos/services/keyring-auto-unlock" \
  "$decoy/.github/scripts" "$tmp/bin"
cp "$runner" "$real/.github/scripts/run-keyring-auto-unlock-test.sh"
for f in keyring-auto-unlock.test.sh keyring-password-stash.sh \
  keyring-auto-unlock.sh; do
  printf '#!/usr/bin/env bash\nexit 0\n' \
    >"$real/nixos/services/keyring-auto-unlock/$f"
done
printf '<!-- fixture -->\n' >"$real/.github/scripts/dbus-session.conf"
ln -s "$real/.github/scripts/run-keyring-auto-unlock-test.sh" \
  "$decoy/.github/scripts/run-keyring-auto-unlock-test.sh"

for cmd in install mkdir sudo; do
  printf '#!/usr/bin/env bash\nexit 0\n' >"$tmp/bin/$cmd"
  chmod +x "$tmp/bin/$cmd"
done
cat >"$tmp/bin/python3" <<'STUB'
#!/usr/bin/env bash
echo "fixture-python3-reached" >&2
exit 3
STUB
chmod +x "$tmp/bin/python3"

out=""
if out="$(PATH="$tmp/bin:$PATH" bash \
  "$decoy/.github/scripts/run-keyring-auto-unlock-test.sh" 2>&1)"; then
  echo "FAIL: fixture runner unexpectedly succeeded: $out" >&2
  exit 1
fi
case "$out" in
*missing*)
  echo "FAIL: runner anchored to decoy tree: $out" >&2
  exit 1
  ;;
*fixture-python3-reached*) ;;
*)
  echo "FAIL: runner did not reach stubbed leg: $out" >&2
  exit 1
  ;;
esac

# Empty mktemp output (#24242): a stub mktemp printing nothing
# (exit 0) must fail closed naming mktemp before any install leg,
# never deriving root-path install targets from an empty STAGE.
printf '#!/usr/bin/env bash\nexit 0\n' >"$tmp/bin/mktemp"
chmod +x "$tmp/bin/mktemp"
out=""
if out="$(PATH="$tmp/bin:$PATH" bash \
  "$real/.github/scripts/run-keyring-auto-unlock-test.sh" 2>&1)"; then
  echo "FAIL: empty mktemp output unexpectedly succeeded: $out" >&2
  exit 1
fi
case "$out" in
*"mktemp -d failed"*) ;;
*)
  echo "FAIL: empty mktemp output not named: $out" >&2
  exit 1
  ;;
esac
rm "$tmp/bin/mktemp"

# Usage contract unchanged: any argument is a usage error.
if bash "$runner" extra >/dev/null 2>&1; then
  echo "FAIL: runner accepted an argument" >&2
  exit 1
fi

echo "run-keyring-auto-unlock-test symlink test: passed"
