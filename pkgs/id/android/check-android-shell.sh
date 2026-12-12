#!/usr/bin/env bash
# Structural smoke test for the Android shell (no SDK or emulator needed).
# Argument contract: takes no arguments; reject them before reading files.
set -euo pipefail
if [ "$#" -gt 0 ]; then
  echo "usage: check-android-shell.sh (takes no arguments)" >&2
  # %q keeps a newline-bearing argument on one line: echoing it raw
  # would let it forge a PASS/FAIL verdict line in CI output (#23863).
  printf 'check-android-shell.sh: usage error: unexpected argument: %q\n' "$1" >&2
  exit 2
fi
cd "$(dirname "$0")"
python3 -I - <<'PY'
import pathlib
import stat
import xml.etree.ElementTree as ET

root = pathlib.Path(".")


def read_regular(path):
    # A FIFO/device in place of a checked file would hang read_text()
    # or ET.parse() forever instead of failing the gate (#23863).
    assert stat.S_ISREG(path.stat().st_mode), f"{path} must be a regular file"
    return path.read_text()


def strip_comments(text, nested, blank_strings=True):
    # Substring assertions over raw text pass on commented-out code:
    # `// adapter.enableForegroundDispatch(...)` kept every required
    # token present while the wiring was dead (#23939). Strip line and
    # block comments, string-literal aware (a "//" inside a string is
    # not a comment). String/char literal contents are blanked by
    # default: a required token carried only inside a string
    # (`val fake = "enableForegroundDispatch"`) must not satisfy a
    # code assertion (#23981). Callers that legitimately assert a
    # string's contents (loadLibrary("id_android_remote"), "cargo")
    # pass blank_strings=False for that one check. Block comments
    # nest in Kotlin/Rust, not in Java.
    out = []
    i, n = 0, len(text)
    while i < n:
        two = text[i : i + 2]
        if two == "//":
            end = text.find("\n", i)
            i = n if end < 0 else end
        elif two == "/*":
            depth, i = 1, i + 2
            while i < n and depth:
                if text[i : i + 2] == "/*" and nested:
                    depth, i = depth + 1, i + 2
                elif text[i : i + 2] == "*/":
                    depth, i = depth - 1, i + 2
                else:
                    i += 1
            out.append(" ")
        elif text[i : i + 3] == '"""':
            end = text.find('"""', i + 3)
            end = n if end < 0 else end + 3
            out.append('""""""' if blank_strings else text[i:end])
            i = end
        elif text[i] == '"':
            j = i + 1
            while j < n and text[j] not in '"\n':
                j += 2 if text[j] == "\\" else 1
            j = min(j + 1, n)
            out.append('""' if blank_strings else text[i:j])
            i = j
        elif text[i] == "'" and i + 2 < n and (text[i + 2] == "'" or text[i + 1] == "\\"):
            # A char literal ('x', '\n'); a Rust lifetime ('a) is not.
            j = i + 1
            while j < n and text[j] not in "'\n":
                j += 2 if text[j] == "\\" else 1
            j = min(j + 1, n)
            out.append("''" if blank_strings else text[i:j])
            i = j
        else:
            out.append(text[i])
            i += 1
    return "".join(out)


def read_code(path, blank_strings=True):
    return strip_comments(
        read_regular(path), path.suffix in (".kt", ".kts", ".rs"), blank_strings
    )


manifest_text = read_regular(root / "app/src/main/AndroidManifest.xml")
manifest = ET.fromstring(manifest_text)
ns = "{http://schemas.android.com/apk/res/android}"
application = manifest.find("application")
assert application is not None, "application element is required"
assert application.get(ns + "allowBackup") == "false", "the PoC must not back up connection inputs"
assert application.get(ns + "usesCleartextTraffic") == "false", "the PoC must not allow cleartext traffic"
# Every declared component is in scope: checking only the first
# <activity> let a second exported activity, a service (e.g. a
# VpnService), a receiver, or a provider pass unseen (#23863).
components = [
    (e.tag, e.get(ns + "name"))
    for e in application
    if e.tag in ("activity", "activity-alias", "service", "receiver", "provider")
]
assert components == [("activity", ".MainActivity")], f"only .MainActivity may be declared, got {components}"
activity = application.find("activity")
assert activity is not None and activity.get(ns + "exported") == "true"
assert activity.find("intent-filter/action").get(ns + "name") == "android.intent.action.MAIN"
# uses-permission-sdk-23 / -sdk-m grant permissions too; a plain
# endswith("uses-permission") scan misses them (#23863).
permissions = [
    e.get(ns + "name")
    for e in manifest
    if e.tag == "uses-permission" or e.tag.startswith("uses-permission-")
]
assert permissions == ["android.permission.INTERNET", "android.permission.NFC"], "shell may request Internet and NFC permissions"
features = [(e.get(ns + "name"), e.get(ns + "required")) for e in manifest if e.tag == "uses-feature"]
assert features == [("android.hardware.nfc", "false")], "NFC must remain the only, optional feature"
for intent_filter in activity.findall("intent-filter"):
    for action in intent_filter.findall("action"):
        assert action.get(ns + "name") in ("android.intent.action.MAIN", "android.nfc.action.NDEF_DISCOVERED"), "unexpected intent action"
    for category in intent_filter.findall("category"):
        assert category.get(ns + "name") in ("android.intent.category.LAUNCHER", "android.intent.category.DEFAULT"), "unexpected intent category"
    for data in intent_filter.findall("data"):
        assert data.get(ns + "scheme") == "id", "only the id:// scheme may be claimed"
        assert data.get(ns + "host") is None and data.get(ns + "mimeType") is None, "no host/mime intent claims"
assert activity.get(ns + "launchMode") == "singleTop", "foreground NDEF dispatch must reuse the active activity"
filters = activity.findall("intent-filter")
assert any(
    any(action.get(ns + "name") == "android.nfc.action.NDEF_DISCOVERED" for action in intent_filter.findall("action"))
    and any(data.get(ns + "scheme") == "id" for data in intent_filter.findall("data"))
    for intent_filter in filters
), "activity must receive id:// NDEF discovery intents"
for gradle_file in ("settings.gradle.kts", "build.gradle.kts", "app/build.gradle.kts"):
  read_regular(root / gradle_file)
source = read_code(root / "app/src/main/java/org/developingtoday/id/MainActivity.kt")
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
handler = source.split("private fun handleNdefIntent", 1)[1].split("@Suppress(\"\")", 1)[0]
for forbidden in ("startActivity(", "ACTION_VIEW", "nativeStart(", "writeToTag", "enableEnrollment", "grantUriPermission("):
  assert forbidden not in handler, f"NDEF handler must not trigger side effect: {forbidden}"
source_strings = read_code(
    root / "app/src/main/java/org/developingtoday/id/MainActivity.kt",
    blank_strings=False,
)
assert "Not connected" in source_strings, "shell must not imply a live relay"
bridge = read_code(root / "app/src/main/java/org/developingtoday/id/NativeBridge.kt")
bridge_strings = read_code(
    root / "app/src/main/java/org/developingtoday/id/NativeBridge.kt",
    blank_strings=False,
)
assert "System.loadLibrary(" in bridge
assert "System.loadLibrary(\"id_android_remote\")" in bridge_strings
assert "external fun nativeStart" in bridge and "external fun nativeSnapshot" in bridge
assert "external fun nativeTouch" in bridge, "shell must expose the touch relay"
assert "setOnTouchListener" in source and "nativeTouch" in source, "surface touches must be relayed"
assert "nativeTouch" in read_code(root / "../crates/id-android-remote/src/android_jni.rs")
assert "AndroidGestures" in read_code(root / "../crates/id-android-remote/src/android_jni.rs"), "touches go through the design's gesture translator"
decoder = read_code(root / "app/src/main/java/org/developingtoday/id/NdefUriDecoder.java")
assert "class NdefUriDecoder" in decoder and "URI" in decoder, "the NDEF URI decoder must be reader-independent"
gradle = read_code(root / "app/build.gradle.kts", blank_strings=False)
assert '"cargo"' in gradle and '"ndk"' in gradle, "Gradle must build the Rust bridge"
native = read_code(root / "../crates/id-android-remote/src/android_jni.rs")
core = read_code(root / "../crates/id-android-remote/src/lib.rs")
assert "nativeStart" in native and "nativeSnapshot" in native and "nativeStop" in native
assert "nativeValidateIdUri" in native and "IdUri::parse(&candidate)" in native, "validation must use id_core's canonical parser"
assert "WorldClient" in core and "WorldProtocol" not in core + native, "the Android process must be a client only"
# Parsed manifest, not raw text: a comment mentioning VpnService is
# not a declaration and must not false-fail (#23981); the component
# allowlist above already forbids any <service>.
assert "VpnService" not in source, "no VPN service may be referenced"
assert not any(
    "VpnService" in (value or "")
    for element in manifest.iter()
    for value in [element.tag, *element.attrib.values()]
), "no VPN service may be declared"
print("PASS: Android remote-drive shell, touch relay, foreground read-only NDEF dispatch, and typed reader states are wired; optional NFC; no VPN or implicit host")
PY

classes="$(mktemp -d)"
if [ -z "$classes" ] || [ ! -d "$classes" ]; then
  echo "FAIL: mktemp did not create the classes directory" >&2
  exit 1
fi
trap 'rm -rf "$classes"' EXIT
javac --release 8 -d "$classes" \
  app/src/main/java/org/developingtoday/id/NdefUriDecoder.java
javac -cp "$classes" -d "$classes" \
  app/src/test/java/org/developingtoday/id/NdefUriDecoderFixtureTest.java
java -ea -cp "$classes" org.developingtoday.id.NdefUriDecoderFixtureTest
