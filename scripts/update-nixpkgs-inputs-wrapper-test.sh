#!/usr/bin/env bash
# Boundary tests for both update-nixpkgs-inputs.sh wrappers (#23897):
# a genuine exit 126/127 from the update must propagate without a
# python3 rerun masking it; missing uv falls back to python3 once.
set -euo pipefail

repo_root="$(cd "$(dirname "$0")/.." && pwd)"
tmp="$(mktemp -d)"
if [[ -z $tmp || ! -d $tmp ]]; then
  echo "mktemp -d failed" >&2
  exit 1
fi
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin" "$tmp/work" "$tmp/cleanbin"
# Controlled PATH: only the tools the wrapper itself needs, so a uv
# installed anywhere on the host PATH cannot leak into the
# missing-uv case.
ln -s "$(command -v python3)" "$tmp/cleanbin/python3"
ln -s "$(command -v dirname)" "$tmp/cleanbin/dirname"
ln -s "$(command -v readlink)" "$tmp/cleanbin/readlink"
# Stub uv: presence is what the wrapper checks; the stub .py below
# uses a sh shebang, so uv itself is never invoked in these cases.
printf '#!/bin/sh\nexit 99\n' >"$tmp/bin/uv"
chmod +x "$tmp/bin/uv"

for wrapper in \
  "$repo_root/scripts/update-nixpkgs-inputs.sh" \
  "$repo_root/pkgs/id/scripts/update-nixpkgs-inputs.sh"; do
  cp "$wrapper" "$tmp/work/update-nixpkgs-inputs.sh"
  # Genuine failure exiting 127: must propagate, exactly one run.
  cat >"$tmp/work/update-nixpkgs-inputs.py" <<EOF
#!/bin/sh
echo run >>"$tmp/runs.log"
exit 127
EOF
  chmod +x "$tmp/work/update-nixpkgs-inputs.py"
  : >"$tmp/runs.log"
  status=0
  PATH="$tmp/bin:$tmp/cleanbin" "$BASH" "$tmp/work/update-nixpkgs-inputs.sh" || status=$?
  if [[ $status -ne 127 ]]; then
    echo "expected genuine 127 to propagate, got $status ($wrapper)" >&2
    exit 1
  fi
  if [[ $(wc -l <"$tmp/runs.log") -ne 1 ]]; then
    echo "update ran more than once on genuine 127 ($wrapper)" >&2
    exit 1
  fi
  # Genuine failure exiting 126: same.
  sed -i 's/exit 127/exit 126/' "$tmp/work/update-nixpkgs-inputs.py"
  : >"$tmp/runs.log"
  status=0
  PATH="$tmp/bin:$tmp/cleanbin" "$BASH" "$tmp/work/update-nixpkgs-inputs.sh" || status=$?
  if [[ $status -ne 126 || $(wc -l <"$tmp/runs.log") -ne 1 ]]; then
    echo "expected genuine 126 once, got status=$status runs=$(wc -l <"$tmp/runs.log") ($wrapper)" >&2
    exit 1
  fi
  # uv missing: python3 fallback runs the script exactly once.
  cat >"$tmp/work/update-nixpkgs-inputs.py" <<EOF
import pathlib, sys
pathlib.Path("$tmp/runs.log").write_text("ran\n")
sys.exit(3)
EOF
  chmod +x "$tmp/work/update-nixpkgs-inputs.py"
  : >"$tmp/runs.log"
  status=0
  PATH="$tmp/cleanbin" "$BASH" "$tmp/work/update-nixpkgs-inputs.sh" || status=$?
  if [[ $status -ne 3 ]] || ! grep -qx ran "$tmp/runs.log"; then
    echo "expected python3 fallback exit 3, got $status ($wrapper)" >&2
    exit 1
  fi
done
# Symlink anchor (#23949): invoking a symlinked wrapper must exec the
# script tree's .py, never the decoy tree's.
for wrapper in \
  "$repo_root/scripts/update-nixpkgs-inputs.sh" \
  "$repo_root/pkgs/id/scripts/update-nixpkgs-inputs.sh"; do
  mkdir -p "$tmp/real" "$tmp/decoy"
  cp "$wrapper" "$tmp/real/update-nixpkgs-inputs.sh"
  printf 'import sys; sys.exit(3)\n' >"$tmp/real/update-nixpkgs-inputs.py"
  printf 'import sys; sys.exit(9)\n' >"$tmp/decoy/update-nixpkgs-inputs.py"
  ln -sf "$tmp/real/update-nixpkgs-inputs.sh" "$tmp/decoy/update-nixpkgs-inputs.sh"
  status=0
  PATH="$tmp/cleanbin" "$BASH" "$tmp/decoy/update-nixpkgs-inputs.sh" || status=$?
  if [[ $status -ne 3 ]]; then
    echo "symlinked wrapper must exec the script tree .py, got $status ($wrapper)" >&2
    exit 1
  fi
done
echo "ok - symlinked wrappers exec the script tree, not the decoy tree"
echo "update-nixpkgs-inputs-wrapper-test: PASS"
