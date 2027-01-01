#!/usr/bin/env bash
# Usage: bash build-release.sh (no arguments). CI builds inputs only, never signs.
set -euo pipefail
# Atlas uses the Launchpad session. Drop retired inputs even on a legacy
# build host and pass only an explicit boolean to Gradle (#31062).
unset LAUNCHPAD_ATLAS_DOOR_TOKEN LAUNCHPAD_ATLAS_DOOR_URL
unset ORG_GRADLE_PROJECT_launchpadAtlasDoorToken ORG_GRADLE_PROJECT_launchpadAtlasDoorUrl
atlas_search_enabled=false
if [[ ${LAUNCHPAD_ATLAS_SEARCH_ENABLED:-} == true ]]; then
  atlas_search_enabled=true
fi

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
url=https://services.gradle.org/distributions/gradle-8.14.5-bin.zip
curl --retry 3 -fsSL "$url" -o "$stage/gradle.zip"
echo "6f74b601422d6d6fc4e1f9a1ab6522f642c2fdcbc15ae33ebd30ba3d7198e854  $stage/gradle.zip" | sha256sum -c -
unzip -qo "$stage/gradle.zip" -d "$stage"

"$stage/gradle-8.14.5/bin/gradle" --no-daemon --max-workers=2 --console=plain \
  -PlaunchpadUnsignedInputs=true "-PlaunchpadAtlasSearchEnabled=$atlas_search_enabled" \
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
