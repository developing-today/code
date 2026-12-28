#!/usr/bin/env bash
# Run on Fleet after :launchpad:testDebugUnitTest at the same revision.
set -euo pipefail
cd "$(dirname "$0")/../.."
debug=../id/android/launchpad/build/intermediates/javac/debug
suffix=today/developing/id/launchpad/PermissionAdmission.class
class=$(find "$debug" -type f -path "*/$suffix" -print -quit)
jar=$(find "${GRADLE_USER_HOME:-$HOME/.gradle}/caches/modules-2/files-2.1/org.json/json/20240303" \
  -name json-20240303.jar -type f -print -quit)
test -s "$class" && test -s "$jar" || {
  echo 'Run the Android debug tests first' >&2
  exit 1
}
build=$(mktemp -d)
trap 'rm -rf -- "$build"' EXIT
export ID_ANDROID_READER_CLASSPATH="$build:${class%/$suffix}:$jar"
javac -d "$build" -cp "$ID_ANDROID_READER_CLASSPATH" test/android/ReaderWire.java
node --experimental-transform-types --test --test-name-pattern='Android reader honors' test/payments-release-currency.test.mjs
