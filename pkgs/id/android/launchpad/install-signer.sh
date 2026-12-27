#!/usr/bin/env bash
# Usage: ANDROID_BUILD_TOOLS=/absolute/sdk/build-tools/35.0.0 bash install-signer.sh (no arguments)
# On the Fleet signing host only. Install a reviewed copy, never a moving checkout.
set -euo pipefail
if (($#)); then echo 'Usage: bash install-signer.sh' >&2; exit 2; fi
cd "$(dirname "$0")"
tools=$(realpath "${ANDROID_BUILD_TOOLS:?Set ANDROID_BUILD_TOOLS}")
for file in aapt zipalign apksigner; do test -x "$tools/$file"; done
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
