#!/usr/bin/env bash
# Usage: ANDROID_BUILD_TOOLS=/absolute/sdk/build-tools/35.0.0 bash install-signer.sh (no arguments)
# On the Fleet signing host only. Install a reviewed copy, never a moving checkout.
set -euo pipefail
if (($#)); then
  echo 'Usage: bash install-signer.sh (takes no arguments)' >&2
  printf 'install-signer.sh: usage error: unexpected argument: %q\n' "$1" >&2
  exit 2
fi
case ${HOME:-} in
  '' | [[:space:]]* | *[[:space:]])
    printf 'install-signer.sh: usage error: HOME must be set and not whitespace-padded: %q\n' "${HOME:-}" >&2
    exit 2
    ;;
esac
if [ ! -d "$HOME" ]; then
  printf 'install-signer.sh: usage error: HOME directory does not exist: %q\n' "$HOME" >&2
  exit 2
fi
cd "$(dirname "$0")"
if [ -z "${ANDROID_BUILD_TOOLS:-}" ] || [ ! -d "$ANDROID_BUILD_TOOLS" ]; then
  printf 'install-signer.sh: usage error: ANDROID_BUILD_TOOLS must point to an existing directory: %q\n' "${ANDROID_BUILD_TOOLS:-}" >&2
  exit 2
fi
tools=$(realpath "$ANDROID_BUILD_TOOLS")
for file in aapt zipalign apksigner; do
  if [ ! -x "$tools/$file" ]; then
    printf 'install-signer.sh: missing executable %s in ANDROID_BUILD_TOOLS (%q)\n' "$file" "$tools" >&2
    exit 1
  fi
done
for payload in publish.py sign-apk.sh id-launchpad-release.service id-launchpad-release.timer; do
  if [ ! -f "$payload" ]; then
    printf 'install-signer.sh: missing required payload file: %s\n' "$payload" >&2
    exit 1
  fi
done
if [[ $tools == /nix/store/*/* ]] && ! command -v nix-store >/dev/null 2>&1; then
  echo 'install-signer.sh: nix-store is required to pin a /nix/store build-tools root' >&2
  exit 1
fi
if ! command -v systemctl >/dev/null 2>&1; then
  echo 'install-signer.sh: systemctl is required to install and enable user units' >&2
  exit 1
fi
root=$HOME/.local/share/id-launchpad-signer
units=$HOME/.config/systemd/user
install -d -m 700 "$root"
mkdir -p "$units"
if [[ $tools == /nix/store/*/* ]]; then
  # Keep the exact, already installed SDK tools alive across garbage collection.
  sdk=${tools#/nix/store/}
  nix-store --add-root "$root/sdk" --realise "/nix/store/${sdk%%/*}" >/dev/null
fi
ln -sfn "$tools" "$root/build-tools"
install -m 700 publish.py sign-apk.sh "$root/"
install -m 644 id-launchpad-release.{service,timer} "$units/"
systemctl --user daemon-reload
systemctl --user enable --now id-launchpad-release.timer
