#!/usr/bin/env bash
# Structural smoke test for the Android shell (no SDK or emulator needed).
# Argument contract: takes no arguments; reject them before reading files.
set -euo pipefail
if [ "$#" -gt 0 ]; then
  echo "usage: check-android-shell.sh (takes no arguments)" >&2
  echo "check-android-shell.sh: usage error: unexpected argument: $1" >&2
  exit 2
fi
cd "$(dirname "$0")"
python3 -I - <<'PY'
import pathlib
import xml.etree.ElementTree as ET

root = pathlib.Path(".")
manifest = ET.parse(root / "app/src/main/AndroidManifest.xml").getroot()
ns = "{http://schemas.android.com/apk/res/android}"
application = manifest.find("application")
assert application is not None, "application element is required"
assert application.get(ns + "allowBackup") == "false", "the PoC must not back up connection inputs"
activity = application.find("activity")
assert activity is not None and activity.get(ns + "name") == ".MainActivity"
assert activity.get(ns + "exported") == "true"
assert activity.find("intent-filter/action").get(ns + "name") == "android.intent.action.MAIN"
permissions = [e.get(ns + "name") for e in manifest if e.tag.endswith("uses-permission")]
assert permissions == ["android.permission.INTERNET", "android.permission.NFC"], "shell may request Internet and NFC permissions"
assert not any("VPN" in p for p in permissions), "PoC must not request VPN permission"
features = [e for e in manifest if e.tag.endswith("uses-feature")]
assert any(e.get(ns + "name") == "android.hardware.nfc" and e.get(ns + "required") == "false" for e in features), "NFC must remain optional"
assert activity.get(ns + "launchMode") == "singleTop", "foreground NDEF dispatch must reuse the active activity"
filters = activity.findall("intent-filter")
assert any(
    any(action.get(ns + "name") == "android.nfc.action.NDEF_DISCOVERED" for action in intent_filter.findall("action"))
    and any(data.get(ns + "scheme") == "id" for data in intent_filter.findall("data"))
    for intent_filter in filters
), "activity must receive id:// NDEF discovery intents"
assert (root / "settings.gradle.kts").is_file()
assert (root / "build.gradle.kts").is_file()
assert (root / "app/build.gradle.kts").is_file()
source = (root / "app/src/main/java/org/developingtoday/id/MainActivity.kt").read_text()
assert "class MainActivity" in source
assert "override fun onNewIntent(intent: Intent)" in source
assert "NfcAdapter.EXTRA_NDEF_MESSAGES" in source
assert "NfcAdapter.ACTION_NDEF_DISCOVERED" in source
assert "enableForegroundDispatch" in source and "disableForegroundDispatch" in source
assert "rawMessages.size != 1" in source, "one and only one NDEF message may be decoded"
assert "PendingIntent.FLAG_MUTABLE" in source and "Build.VERSION_CODES.S" in source, "NFC dispatch must allow the system to attach tag data on Android 12+"
assert "NdefUriDecoder.Record(record.tnf, record.type, record.payload)" in source
assert "NdefUriDecoder.decode(records)" in source
assert "validateNdefCandidate(decoded.uriText())" in source, "NDEF candidates must reach canonical validation"
assert "native.nativeValidateIdUri(candidate)" in source, "candidate validation must use the native canonical parser"
assert "NdefReadOutcome.Malformed" in source and "NdefReadOutcome.ParserUnavailable" in source, "malformed and unavailable parser outcomes must differ"
for outcome in ("ReaderUnavailable", "Denied", "Canceled", "Offline", "UnsupportedPayload"):
  assert f"NdefReadOutcome.{outcome}" in source, f"missing typed NDEF outcome: {outcome}"
handler = source.split("private fun handleNdefIntent", 1)[1].split("@Suppress(\"DEPRECATION\")", 1)[0]
for forbidden in ("startActivity(", "ACTION_VIEW", "nativeStart(", "writeToTag", "enableEnrollment", "grantUriPermission("):
  assert forbidden not in handler, f"NDEF handler must not trigger side effect: {forbidden}"
assert "Not connected" in source, "shell must not imply a live relay"
bridge = (root / "app/src/main/java/org/developingtoday/id/NativeBridge.kt").read_text()
assert "System.loadLibrary(\"id_android_remote\")" in bridge
assert "external fun nativeStart" in bridge and "external fun nativeSnapshot" in bridge
assert "external fun nativeTouch" in bridge, "shell must expose the touch relay"
assert "setOnTouchListener" in source and "nativeTouch" in source, "surface touches must be relayed"
assert "nativeTouch" in (root / "../crates/id-android-remote/src/android_jni.rs").read_text()
assert "AndroidGestures" in (root / "../crates/id-android-remote/src/android_jni.rs").read_text(), "touches go through the design's gesture translator"
decoder = (root / "app/src/main/java/org/developingtoday/id/NdefUriDecoder.java").read_text()
assert "class NdefUriDecoder" in decoder and "URI" in decoder, "the NDEF URI decoder must be reader-independent"
gradle = (root / "app/build.gradle.kts").read_text()
assert '"cargo"' in gradle and '"ndk"' in gradle, "Gradle must build the Rust bridge"
native = (root / "../crates/id-android-remote/src/android_jni.rs").read_text()
core = (root / "../crates/id-android-remote/src/lib.rs").read_text()
assert "nativeStart" in native and "nativeSnapshot" in native and "nativeStop" in native
assert "nativeValidateIdUri" in native and "IdUri::parse(&candidate)" in native, "validation must use id_core's canonical parser"
assert "WorldClient" in core and "WorldProtocol" not in core + native, "the Android process must be a client only"
assert "VpnService" not in source and "VpnService" not in manifest.attrib
print("PASS: Android remote-drive shell, touch relay, foreground read-only NDEF dispatch, and typed reader states are wired; optional NFC; no VPN or implicit host")
PY

classes="$(mktemp -d)"
trap 'rm -rf "$classes"' EXIT
javac --release 8 -d "$classes" \
  app/src/main/java/org/developingtoday/id/NdefUriDecoder.java
javac -cp "$classes" -d "$classes" \
  app/src/test/java/org/developingtoday/id/NdefUriDecoderFixtureTest.java
java -ea -cp "$classes" org.developingtoday.id.NdefUriDecoderFixtureTest
