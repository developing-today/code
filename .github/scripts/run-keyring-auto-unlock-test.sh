#!/usr/bin/env bash
# run-keyring-auto-unlock-test.sh — CI venue for the keyring-auto-unlock
# acceptance suite (code#17824, split from #17799/#17747; the suite is
# the code#10724 oracle).
#
# Why this venue: the suite's leg 1 pins the deployed bug state — a
# freshly started gnome-keyring daemon presenting its default (login)
# collection LOCKED. That state exists only when a real login.keyring
# file is present for the daemon to load: with no keyring file (every
# stock CI runner, any package lineage — Ubuntu 46.2, nixpkgs 46.2 and
# nixpkgs 50 all probed firsthand, runs 46531762776 / 46539163536 /
# 46537825474) the daemon instead presents an ephemeral unlocked
# default and leg 1 fails on environment, not on the mechanism.
#
# This runner reproduces the deployed state faithfully, the fixture
# route named on #17824:
#   1. Under the repo flake.lock nixpkgs pin, pipe a known fixture
#      password to `gnome-keyring-daemon --unlock` in a scratch home:
#      the daemon mints a genuine login.keyring encrypted with that
#      password (firsthand, nix-ci run 46541326232: login.keyring +
#      user.keystore created; a restarted daemon then resolves the
#      default collection to .../collection/login, Locked=true).
#   2. Run the suite with XDG_DATA_HOME pointed at the fixture data
#      dir (the suite sets HOME/XDG_RUNTIME_DIR itself but leaves
#      XDG_DATA_HOME to the environment), so the suite's daemon loads
#      the fixture keyring and leg 1 sees the deployed restart state.
#      Leg 3 is unaffected in outcome: the unlocker feeds the suite's
#      random cached password, which is not the fixture password, so
#      the collection stays locked and the still-locked report stands.
# Leg 1's assertion is unchanged; nothing in the suite is modified.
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

# Resolve symlinks before anchoring (#24126): dirname of the
# invocation path is the symlink's tree, not this script's tree, so a
# symlinked invocation would stage/run the decoy tree's suite.
script_path="$(readlink -f "${BASH_SOURCE[0]}")" || script_path=""
if [ -z "$script_path" ] || [ ! -f "$script_path" ]; then
  echo "run-keyring-auto-unlock-test: usage error: cannot resolve script path: ${BASH_SOURCE[0]}" >&2
  exit 2
fi
ROOT="$(cd "$(dirname "$script_path")/../.." && pwd)"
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

# Guard the mktemp result before use (#24242): an empty result
# would make the install targets below root paths
# (/keyring-password-stash) and export an empty KEYRING_CI_STAGE.
STAGE="$(mktemp -d "${TMPDIR:-/tmp}/keyring-ci.XXXXXX")" || STAGE=""
if [ -z "${STAGE}" ] || [ ! -d "${STAGE}" ]; then
  echo "run-keyring-auto-unlock-test: mktemp -d failed" >&2
  exit 1
fi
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
# node) so the venue tracks the deployed-era package set.
NIXPKGS_REV="$(python3 -c 'import json; print(json.load(open("flake.lock"))["nodes"]["nixpkgs"]["locked"]["rev"])')"
[ -n "${NIXPKGS_REV}" ] || {
  echo "could not read nixpkgs rev from flake.lock" >&2
  exit 1
}

# Fixture password for the minted login.keyring: a CI-only constant
# protecting an empty keyring that exists for one job run.
FIXTURE_PW="keyring-ci-fixture-password"
export KEYRING_CI_STAGE="${STAGE}"
export KEYRING_CI_FIXTURE_PW="${FIXTURE_PW}"
export KEYRING_CI_SUITE="${ROOT}/${SUITE}"

exec nix shell "github:NixOS/nixpkgs/${NIXPKGS_REV}#gnome-keyring" \
  "github:NixOS/nixpkgs/${NIXPKGS_REV}#keyutils" \
  "github:NixOS/nixpkgs/${NIXPKGS_REV}#dbus" \
  "github:NixOS/nixpkgs/${NIXPKGS_REV}#systemd" \
  --command bash -c '
    set -euo pipefail
    # The suite reads its kernel-key stash back by key ID (keyctl
    # pipe), which needs possessor rights: the key must be reachable
    # from the process session keyring. A PAM session links the UID
    # keyring into the session keyring (pam_keyinit) — the deployed
    # state — but the systemd session keyring on the runner does not, and
    # keys created here carry possessor-only permissions (user byte
    # zero; firsthand probe, nix-ci run 46544958590), so ID reads
    # fail with EACCES until the link exists (remedy proven firsthand
    # in run 46546331543). Reproduce the PAM-session link here.
    keyctl link @u @s
    FIX_HOME="${KEYRING_CI_STAGE}/fixture-home"
    FIX_DATA="${KEYRING_CI_STAGE}/fixture-data"
    FIX_RUN="${KEYRING_CI_STAGE}/fixture-run"
    mkdir -p "${FIX_HOME}" "${FIX_DATA}" "${FIX_RUN}"
    chmod 700 "${FIX_RUN}"
    env HOME="${FIX_HOME}" XDG_RUNTIME_DIR="${FIX_RUN}" XDG_DATA_HOME="${FIX_DATA}" \
      dbus-run-session -- bash -c "printf %s \"\${KEYRING_CI_FIXTURE_PW}\" | gnome-keyring-daemon --unlock >/dev/null"
    [ -f "${FIX_DATA}/keyrings/login.keyring" ] || {
      echo "fixture mint failed: no login.keyring under ${FIX_DATA}/keyrings" >&2
      exit 1
    }
    echo "fixture: minted ${FIX_DATA}/keyrings/login.keyring"
    env STASH_BIN="${KEYRING_CI_STAGE}/keyring-password-stash" \
      UNLOCK_BIN="${KEYRING_CI_STAGE}/keyring-auto-unlock" \
      XDG_DATA_HOME="${FIX_DATA}" \
      bash "${KEYRING_CI_SUITE}"
  '
