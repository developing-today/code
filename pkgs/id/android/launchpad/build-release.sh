#!/usr/bin/env bash
# Usage: bash build-release.sh (no arguments). CI builds inputs only, never signs.
# Atlas search (#31062): the release build points the app's Atlas
# surface at the pm-search door (a public URL, stated literally)
# and passes the door's launchpad-scoped app token from the
# LAUNCHPAD_ATLAS_DOOR_TOKEN environment variable when the build
# host provides one. Absent the variable the build stays
# unconfigured — the surface reports not-configured and never
# calls out. The token is never a literal here.
set -euo pipefail
if (($#)); then
  echo 'Usage: bash build-release.sh' >&2
  exit 2
fi
cd "$(dirname "$0")/.."
: "${ANDROID_HOME:?Android SDK required}"
[[ -d $ANDROID_HOME ]] || {
  echo 'Android SDK directory (ANDROID_HOME) does not exist.' >&2
  exit 1
}
if [[ -n ${JAVA_HOME_17_X64:-} ]]; then export JAVA_HOME="$JAVA_HOME_17_X64"; fi
for tool in java curl sha256sum unzip git python3 tar; do
  command -v "$tool" >/dev/null 2>&1 || {
    echo "Missing required build tool: $tool" >&2
    exit 1
  }
done
stage="$(mktemp -d)"
trap 'rm -rf -- "$stage"' EXIT
url=https://services.gradle.org/distributions/gradle-8.11.1-bin.zip
curl --retry 3 -fsSL "$url" -o "$stage/gradle.zip"
echo "f397b287023acdba1e9f6fc5ea72d22dd63669d59ed4a289a29b1a76eee151c6  $stage/gradle.zip" | sha256sum -c -
unzip -qo "$stage/gradle.zip" -d "$stage"

atlas_gradle_args=(-PlaunchpadAtlasDoorUrl=https://pm-search-door.developing-today.workers.dev)
if [[ -n ${LAUNCHPAD_ATLAS_DOOR_TOKEN:-} ]]; then
  atlas_gradle_args+=(-PlaunchpadAtlasDoorToken="$LAUNCHPAD_ATLAS_DOOR_TOKEN")
fi

"$stage/gradle-8.11.1/bin/gradle" --no-daemon --max-workers=2 --console=plain \
  -PlaunchpadUnsignedInputs=true "${atlas_gradle_args[@]}" \
  :launchpad:verifyPrivateOfflineModules \
  :launchpad:testReleaseUnitTest :launchpad:testDebugUnitTest

out=launchpad/build/release-input
rm -rf -- "$out"
mkdir -p "$out"
cp launchpad/build/outputs/apk/release/launchpad-release-unsigned.apk "$out/release-unsigned.apk"
git rev-parse HEAD >"$out/REVISION"
# A directory-only APK is useful in development but must never be published.
python3 launchpad/verify_offline.py "$out/release-unsigned.apk" ../../id-explorer/built/try/player
tar -C ../../id-explorer/built -czf "$out/id-launchpad-web.tar.gz" try
sha256sum "$out"/*
