#!/usr/bin/env bash
# run-keyring-auto-unlock-test.sh — CI venue for the keyring-auto-unlock
# acceptance suite (code#17824, split from #17799/#17747; the suite is
# the code#10724 oracle).
#
# Why a nix venue: with Ubuntu's packaged gnome-keyring the suite
# starts but leg 1 fails — a daemon started against a scratch HOME
# does not present the fresh default collection as Locked=true
# (firsthand: scripts-test run 46531762776, recorded on #17824). On
# the deployed NixOS system the same suite passes: the locked
# fresh-state presentation is a property of the nixpkgs-packaged
# gnome-keyring. This runner therefore executes the suite under the
# repo flake's own locked nixpkgs (gnome-keyring, keyutils, dbus,
# systemd for busctl) — the deployed packages — instead of weakening
# leg 1's assertion to fit a foreign package.
#
# The nixpkgs dbus-daemon reads its session configuration from the
# compiled-in sysconfdir (/etc/dbus-1/session.conf), which a stock
# runner does not provide for it; the vendored minimal session config
# (.github/scripts/dbus-session.conf) is installed there first.
#
# Argument contract (#3352): this script takes no arguments; anything
# else is a usage error. The suite location is fixed in-repo.
set -euo pipefail

if [ $# -ne 0 ]; then
  echo "usage: run-keyring-auto-unlock-test.sh (no arguments)" >&2
  exit 2
fi

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "${ROOT}"

SUITE="nixos/services/keyring-auto-unlock/keyring-auto-unlock.test.sh"
STASH_SRC="nixos/services/keyring-auto-unlock/keyring-password-stash.sh"
UNLOCK_SRC="nixos/services/keyring-auto-unlock/keyring-auto-unlock.sh"
for f in "${SUITE}" "${STASH_SRC}" "${UNLOCK_SRC}" ".github/scripts/dbus-session.conf"; do
  [ -f "${f}" ] || {
    echo "missing ${f}" >&2
    exit 1
  }
done

STAGE="$(mktemp -d "${TMPDIR:-/tmp}/keyring-ci.XXXXXX")"
trap 'rm -rf "${STAGE}"' EXIT
install -m 0755 "${STASH_SRC}" "${STAGE}/keyring-password-stash"
install -m 0755 "${UNLOCK_SRC}" "${STAGE}/keyring-auto-unlock"

# Install the vendored session-bus config where the nixpkgs
# dbus-daemon looks for it. Direct write when permitted, sudo
# otherwise (GitHub-hosted runners carry passwordless sudo).
if mkdir -p /etc/dbus-1 2>/dev/null && [ -w /etc/dbus-1 ]; then
  install -m 0644 .github/scripts/dbus-session.conf /etc/dbus-1/session.conf
else
  sudo mkdir -p /etc/dbus-1
  sudo install -m 0644 .github/scripts/dbus-session.conf /etc/dbus-1/session.conf
fi

# The nixpkgs pin is read from this repo's flake.lock (the `nixpkgs`
# node): leg 1's locked-fresh-state presentation is a property of
# that pin's gnome-keyring. The follows-chain head (gnome-keyring 50)
# presents the fresh default collection unlocked and fails leg 1 —
# firsthand, nix-ci run 46537825474 on this branch.
NIXPKGS_REV="$(python3 -c 'import json; print(json.load(open("flake.lock"))["nodes"]["nixpkgs"]["locked"]["rev"])')"
[ -n "${NIXPKGS_REV}" ] || {
  echo "could not read nixpkgs rev from flake.lock" >&2
  exit 1
}
exec nix shell "github:NixOS/nixpkgs/${NIXPKGS_REV}#gnome-keyring" \
  "github:NixOS/nixpkgs/${NIXPKGS_REV}#keyutils" \
  "github:NixOS/nixpkgs/${NIXPKGS_REV}#dbus" \
  "github:NixOS/nixpkgs/${NIXPKGS_REV}#systemd" \
  --command env \
  STASH_BIN="${STAGE}/keyring-password-stash" \
  UNLOCK_BIN="${STAGE}/keyring-auto-unlock" \
  bash "${SUITE}"
