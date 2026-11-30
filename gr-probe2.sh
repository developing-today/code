#!/usr/bin/env bash
# Lane 0900-GR probe 2: re-run the 9 zstd-dependent suites with zstd present.
set -u
cd "$(dirname "$0")"

if ! command -v zstd >/dev/null 2>&1; then
  echo "PROBE2 zstd missing, trying apt"
  sudo -n apt-get update -qq && sudo -n apt-get install -y -qq zstd || echo "PROBE2 apt failed"
fi
if ! command -v zstd >/dev/null 2>&1; then
  echo "PROBE2 zstd still missing, trying nix shell"
  nix --extra-experimental-features "nix-command flakes" shell nixpkgs#zstd -c bash gr-probe2-inner.sh
  echo "PROBE2 DONE-VIA-NIX"
  exit 0
fi
command -v zstd
bash gr-probe2-inner.sh
echo "PROBE2 DONE"
