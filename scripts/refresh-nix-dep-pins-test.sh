#!/usr/bin/env bash
# Contract tests for refresh-nix-dep-pins.sh argument handling (#23810).
set -euo pipefail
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
echo 'refresh-nix-dep-pins tests passed'
