#!/usr/bin/env bash
# On Fleet, use the Android debug classes built from this checkout.
set -euo pipefail
cd "$(dirname "$0")/../.."
build=$(mktemp -d)
trap 'rm -rf -- "$build"' EXIT
export ID_READER_JSON_PATH="$build/json-path"
gradle --no-daemon --max-workers=2 --console=plain -PlaunchpadUnsignedInputs=true \
  -p ../id/android -I "$PWD/test/android/reader-wire.gradle" :launchpad:readerWireJson
jar=$(cat "$ID_READER_JSON_PATH")
debug=../id/android/launchpad/build/intermediates/javac/debug
suffix=today/developing/id/launchpad/PermissionAdmission.class
class=$(find "$debug" -type f -path "*/$suffix" -print -quit)
test -s "$class" && test -s "$jar" || {
  echo 'Missing Android debug test dependencies' >&2
  exit 1
}
export ID_ANDROID_READER_CLASSPATH="$build:${class%/$suffix}:$jar"
javac -d "$build" -cp "$ID_ANDROID_READER_CLASSPATH" test/android/ReaderWire.java
node --experimental-transform-types --test --test-name-pattern='Android reader honors' test/payments-release-currency.test.mjs
