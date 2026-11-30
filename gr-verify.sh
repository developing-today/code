#!/usr/bin/env bash
# Lane 0900-GR verification for #17761: run all 23 nixos/home suites with
# zstd present (apt, falling back to a nix-shell zstd). Temporary file.
set -u
cd "$(dirname "$0")"
if ! command -v zstd >/dev/null 2>&1; then
  sudo -n apt-get update -qq && sudo -n apt-get install -y -qq zstd || echo "VERIFY apt failed"
fi
if ! command -v zstd >/dev/null 2>&1; then
  echo "VERIFY falling back to nix shell zstd"
  nix --extra-experimental-features "nix-command flakes" shell nixpkgs#zstd -c bash gr-verify-inner.sh
  exit 0
fi
bash gr-verify-inner.sh
