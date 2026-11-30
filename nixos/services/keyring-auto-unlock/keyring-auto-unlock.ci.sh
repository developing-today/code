#!/usr/bin/env bash
# keyring-auto-unlock.ci.sh — CI runner for keyring-auto-unlock.test.sh
# (code#17824, split from #17799 / #17747).
#
# Command line: no arguments. Anything else is a usage error (exit 2),
# declared up front per the operator-script argument contract (#3352).
#
# Why this runner exists: the suite needs dbus-run-session, keyctl and
# a gnome-keyring daemon whose fresh-state behaviour matches the
# deployed NixOS system. Ubuntu's packaged gnome-keyring does not
# present a fresh default collection as locked (run 46531762776, on
# #17799), so the suite runs under the nixpkgs gnome-keyring — the
# deployed package family — provided by `nix shell`, in the nix-ci
# host-eval job (ubuntu-latest, where nix is already installed and the
# job runs as the non-root runner user; gnome-keyring-daemon aborts
# dropping capabilities when run as root).
#
# Two venue shims, both confined to a mktemp dir:
# - The packaged stash/unlock scripts carry no shebang (default.nix
#   wraps them with writeShellApplication on the deployed system), so
#   the runner materialises them with a bash shebang for STASH_BIN /
#   UNLOCK_BIN, the suite's documented CI knobs.
# - The nix dbus-run-session looks for /etc/dbus-1/session.conf, which
#   the stock runner does not carry; a PATH shim passes the nix store
#   session.conf via --config-file instead. The gnome-keyring share
#   dir joins XDG_DATA_DIRS so the Secret Service name is visible.
set -euo pipefail

if [ $# -ne 0 ]; then
  echo "usage: keyring-auto-unlock.ci.sh (no arguments)" >&2
  exit 2
fi

cd "$(dirname "$0")/../../.."

if [ "${KEYRING_CI_INNER:-0}" != "1" ]; then
  command -v nix >/dev/null || {
    echo "need nix on PATH (the nix-ci host-eval job provides it)" >&2
    exit 2
  }
  BIN_DIR="$(mktemp -d)"
  trap 'rm -rf "${BIN_DIR}"' EXIT
  for pair in "keyring-password-stash.sh keyring-password-stash" "keyring-auto-unlock.sh keyring-auto-unlock"; do
    set -- $pair
    { printf '#!/usr/bin/env bash\n'; cat "nixos/services/keyring-auto-unlock/$1"; } > "${BIN_DIR}/$2"
    chmod +x "${BIN_DIR}/$2"
  done
  export STASH_BIN="${BIN_DIR}/keyring-password-stash"
  export UNLOCK_BIN="${BIN_DIR}/keyring-auto-unlock"
  KEYRING_CI_INNER=1 exec nix shell nixpkgs#gnome-keyring nixpkgs#dbus nixpkgs#keyutils nixpkgs#systemd \
    --command bash nixos/services/keyring-auto-unlock/keyring-auto-unlock.ci.sh
fi

# Inner: inside the nix shell.
SHIM_DIR="$(mktemp -d)"
trap 'rm -rf "${SHIM_DIR}"' EXIT
REAL_DRS="$(command -v dbus-run-session)"
SESSION_CONF="$(cd "$(dirname "${REAL_DRS}")/../share/dbus-1" && pwd)/session.conf"
[ -f "${SESSION_CONF}" ] || {
  echo "no nix session.conf at ${SESSION_CONF}" >&2
  exit 2
}
{
  printf '#!/usr/bin/env bash\n'
  printf 'exec %s --config-file %s "$@"\n' "${REAL_DRS}" "${SESSION_CONF}"
} > "${SHIM_DIR}/dbus-run-session"
chmod +x "${SHIM_DIR}/dbus-run-session"
GK_SHARE="$(cd "$(dirname "$(command -v gnome-keyring-daemon)")/../share" && pwd)"
export XDG_DATA_DIRS="${GK_SHARE}:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
export PATH="${SHIM_DIR}:${PATH}"
exec bash nixos/services/keyring-auto-unlock/keyring-auto-unlock.test.sh
