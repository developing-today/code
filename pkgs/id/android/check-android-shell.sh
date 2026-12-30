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



def _string_end(text, start, templates):
    # Index just past the string literal at text[start] (a quote).
    # With templates, a "${ ... }" expression is skipped whole: it may
    # contain nested strings whose quotes must not end this literal
    # early ("${"inner"}" is one Kotlin string, #24025).
    n = len(text)
    if text[start : start + 3] == '\"\"\"':
        i = start + 3
        while i < n:
            if templates and text[i : i + 2] == "${":
                i = _template_expr_end(text, i)
            elif text[i : i + 3] == '\"\"\"':
                return i + 3
            else:
                i += 1
        return n
    i = start + 1
    while i < n and text[i] not in '"\n':
        if text[i] == "\\":
            i += 2
        elif templates and text[i : i + 2] == "${":
            i = _template_expr_end(text, i)
        else:
            i += 1
    return min(i + 1, n)

def _template_expr_end(text, start):
    # text[start:start+2] == "${": return the index just past the
    # matching "}", skipping nested strings/chars/comments so a brace
    # inside them does not close the template early.
    depth, i, n = 1, start + 2, len(text)
    while i < n and depth:
        two = text[i : i + 2]
        if two == "//":
            end = text.find("\n", i)
            i = n if end < 0 else end
        elif two == "/*":
            depth_c, i = 1, i + 2
            while i < n and depth_c:
                if text[i : i + 2] == "/*":
                    depth_c, i = depth_c + 1, i + 2
                elif text[i : i + 2] == "*/":
                    depth_c, i = depth_c - 1, i + 2
                else:
                    i += 1
        elif text[i] == '"':
            i = _string_end(text, i, True)
        elif text[i] == "'":
            i += 1
            while i < n and text[i] not in "'\n":
                i += 2 if text[i] == "\\" else 1
            i = min(i + 1, n)
        elif text[i] == "{":
            depth, i = depth + 1, i + 1
        elif text[i] == "}":
            depth, i = depth - 1, i + 1
        else:
            i += 1
    return i


def _blank_template(content, raw):
    # Blank a Kotlin string's literal parts but keep its template
    # code: "${expr}" is a real expression and "$name" a real
    # reference, so blanking them with the literal false-fails any
    # required wiring that appears only inside a template (#24025).
    out, i, n = [], 0, len(content)
    while i < n:
        if content[i] == "\\" and not raw:
            i += 2
        elif content[i : i + 2] == "${":
            end = _template_expr_end(content, i)
            expr = content[i + 2 : max(i + 2, end - 1)]
            out.append("${" + strip_comments(expr, True, True, True) + "}")
            i = end
        elif content[i] == "$" and i + 1 < n and (content[i + 1].isalpha() or content[i + 1] == "_"):
            j = i + 1
            while j < n and (content[j].isalnum() or content[j] == "_"):
                j += 1
            out.append(content[i:j])
            i = j
        else:
            i += 1
    return "".join(out)


def strip_comments(text, nested, blank_strings=True, templates=False):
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
    # nest in Kotlin/Rust, not in Java. Kotlin string templates are
    # code, not literal: with templates=True their expressions and
    # $name references survive blanking (#24025); Rust/Java strings
    # have no templates and stay fully blanked.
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
        elif text[i : i + 3] == '\"\"\"':
            end = _string_end(text, i, templates)
            if not blank_strings:
                out.append(text[i:end])
            elif templates:
                inner = text[i + 3 : max(i + 3, end - 3)]
                out.append('\"\"\"' + _blank_template(inner, raw=True) + '\"\"\"')
            else:
                out.append('\"\"\"\"\"\"')
            i = end
        elif text[i] == '"':
            j = _string_end(text, i, templates)
            if not blank_strings:
                out.append(text[i:j])
            elif templates:
                out.append('"' + _blank_template(text[i + 1 : max(i + 1, j - 1)], raw=False) + '"')
            else:
                out.append('""')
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
        read_regular(path),
        path.suffix in (".kt", ".kts", ".rs"),
        blank_strings,
        templates=path.suffix in (".kt", ".kts"),
    )


def call_string_args(text, name):
    # The string-literal arguments of the first name(...) call in
    # code, or None. Comments and strings are skipped while locating
    # the call, so a stray literal — or a raw string carrying fake
    # call text — cannot satisfy the assertion (#24025, #24052).
    # Non-string arguments are recorded as None so positions stay
    # honest.
    i, n = 0, len(text)
    while i < n:
        two = text[i : i + 2]
        if two == "//":
            end = text.find("\n", i)
            i = n if end < 0 else end
        elif two == "/*":
            depth, i = 1, i + 2
            while i < n and depth:
                if text[i : i + 2] == "/*":
                    depth, i = depth + 1, i + 2
                elif text[i : i + 2] == "*/":
                    depth, i = depth - 1, i + 2
                else:
                    i += 1
        elif text[i : i + 3] == '\"\"\"':
            end = text.find('\"\"\"', i + 3)
            i = n if end < 0 else end + 3
        elif text[i] == '"':
            j = i + 1
            while j < n and text[j] not in '"\n':
                j += 2 if text[j] == "\\" else 1
            i = min(j + 1, n)
        elif text.startswith(name, i) and not (
            i > 0 and (text[i - 1].isalnum() or text[i - 1] in "_.$")
        ):
            j = i + len(name)
            while j < n and text[j] in " \t\r\n":
                j += 1
            if j < n and text[j] == "(":
                return _parse_call_args(text, j)
            i = j
        else:
            i += 1
    return None


def command_line_string_args(text):
    return call_string_args(text, "commandLine")


def assigned_text_literals(text):
    # String literals assigned to a `text` property in real code
    # (`status.text = "Not connected"`, `text = "Not connected"`).
    # Comments and strings are skipped while locating the assignment,
    # so a stray "Not connected" literal — or a raw string carrying
    # fake assignment text — cannot satisfy the assertion (#24052).
    values, i, n = [], 0, len(text)
    while i < n:
        two = text[i : i + 2]
        if two == "//":
            end = text.find("\n", i)
            i = n if end < 0 else end
        elif two == "/*":
            depth, i = 1, i + 2
            while i < n and depth:
                if text[i : i + 2] == "/*":
                    depth, i = depth + 1, i + 2
                elif text[i : i + 2] == "*/":
                    depth, i = depth - 1, i + 2
                else:
                    i += 1
        elif text[i : i + 3] == '\"\"\"':
            end = text.find('"""', i + 3)
            i = n if end < 0 else end + 3
        elif text[i] == '"':
            i = _string_end(text, i, True)
        elif text.startswith("text", i) and not (
            i > 0 and (text[i - 1].isalnum() or text[i - 1] == "_")
        ) and not (i + 4 < n and (text[i + 4].isalnum() or text[i + 4] == "_")):
            j = i + 4
            while j < n and text[j] in " \t\r\n":
                j += 1
            if j < n and text[j] == "=" and text[j : j + 2] != "==":
                j += 1
                while j < n and text[j] in " \t\r\n":
                    j += 1
                if j < n and text[j] == '"' and text[j : j + 3] != '\"\"\"':
                    end = _string_end(text, j, True)
                    inner = text[j + 1 : max(j + 1, end - 1)]
                    if "${" not in inner and "$" not in inner:
                        values.append(inner.replace('\\"', '"').replace("\\\\", "\\"))
                    i = end
                    continue
            i += 4
        else:
            i += 1
    return values


def _parse_call_args(text, open_paren):
    args, i, n, depth = [], open_paren + 1, len(text), 1
    expect_arg = True
    while i < n and depth:
        two = text[i : i + 2]
        if two == "//":
            end = text.find("\n", i)
            i = n if end < 0 else end
        elif two == "/*":
            d, i = 1, i + 2
            while i < n and d:
                if text[i : i + 2] == "/*":
                    d, i = d + 1, i + 2
                elif text[i : i + 2] == "*/":
                    d, i = d - 1, i + 2
                else:
                    i += 1
        elif text[i] in " \t\r\n,":
            if text[i] == "," and depth == 1:
                expect_arg = True
            i += 1
        elif text[i] == "(":
            depth, i = depth + 1, i + 1
            if depth == 2 and expect_arg:
                args.append(None)
                expect_arg = False
        elif text[i] == ")":
            depth, i = depth - 1, i + 1
        elif text[i : i + 3] == '\"\"\"':
            end = text.find('\"\"\"', i + 3)
            end = n if end < 0 else end + 3
            if depth == 1 and expect_arg:
                args.append(None)
                expect_arg = False
            i = end
        elif text[i] == '"':
            j, value = i + 1, []
            while j < n and text[j] not in '"\n':
                if text[j] == "\\" and j + 1 < n:
                    value.append(text[j + 1])
                    j += 2
                else:
                    value.append(text[j])
                    j += 1
            if depth == 1 and expect_arg:
                args.append("".join(value))
                expect_arg = False
            i = min(j + 1, n)
        else:
            if depth == 1 and expect_arg and not text[i].isspace():
                args.append(None)
                expect_arg = False
            i += 1
    return args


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
# Parsed assignment/call, not string-view substring: a stray
# "Not connected" literal or a raw string carrying fake
# loadLibrary text must not satisfy these (#24052, cf. #24025).
assert "Not connected" in assigned_text_literals(
    read_regular(root / "app/src/main/java/org/developingtoday/id/MainActivity.kt")
), "shell must not imply a live relay"
bridge = read_code(root / "app/src/main/java/org/developingtoday/id/NativeBridge.kt")
load_args = call_string_args(
    read_regular(root / "app/src/main/java/org/developingtoday/id/NativeBridge.kt"),
    "System.loadLibrary",
)
assert load_args == ["id_android_remote"], (
    f"NativeBridge must load id_android_remote via System.loadLibrary, got {load_args}"
)
assert "external fun nativeStart" in bridge and "external fun nativeSnapshot" in bridge
assert "external fun nativeTouch" in bridge, "shell must expose the touch relay"
assert "setOnTouchListener" in source and "nativeTouch" in source, "surface touches must be relayed"
assert "nativeTouch" in read_code(root / "../crates/id-android-remote/src/android_jni.rs")
assert "AndroidGestures" in read_code(root / "../crates/id-android-remote/src/android_jni.rs"), "touches go through the design's gesture translator"
decoder = read_code(root / "app/src/main/java/org/developingtoday/id/NdefUriDecoder.java")
assert "class NdefUriDecoder" in decoder and "URI" in decoder, "the NDEF URI decoder must be reader-independent"
gradle_args = command_line_string_args(read_regular(root / "app/build.gradle.kts"))
assert gradle_args is not None and gradle_args[:2] == ["cargo", "ndk"], (
    f"Gradle must build the Rust bridge via commandLine(\"cargo\", \"ndk\", ...), got {gradle_args}"
)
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
javac --release 17 -d "$classes" \
  app/src/main/java/org/developingtoday/id/NdefUriDecoder.java
javac -cp "$classes" -d "$classes" \
  app/src/test/java/org/developingtoday/id/NdefUriDecoderFixtureTest.java
java -ea -cp "$classes" org.developingtoday.id.NdefUriDecoderFixtureTest

python3 -I - <<'PY'
import json
import pathlib
import re

root = pathlib.Path(".")
contract_path = root / "../contract/iroh-relay-ping-hosts.v1.json"
contract = json.loads(contract_path.read_text(encoding="utf-8"))
assert contract.get("schema") == "iroh-relay-ping-hosts/v1", (
    f"unexpected relay contract schema: {contract.get('schema')}"
)
expected_hosts = contract.get("hosts")
assert (
    isinstance(expected_hosts, list)
    and expected_hosts
    and all(isinstance(h, str) and h for h in expected_hosts)
    and len(expected_hosts) == len(set(expected_hosts))
), f"invalid hosts in {contract_path}: {expected_hosts!r}"

java_path = root / "launchpad/src/main/java/today/developing/id/launchpad/HostedLinks.java"
java_text = java_path.read_text(encoding="utf-8")
java_match = re.search(
    r"IROH_RELAY_PING_HOSTS\s*=\s*\{([^}]*)\};",
    java_text,
    re.DOTALL,
)
assert java_match is not None, f"IROH_RELAY_PING_HOSTS array not found in {java_path}"
java_hosts = re.findall(r'"([^"]+)"', java_match.group(1))
assert java_hosts == expected_hosts, (
    f"HostedLinks.java relay hosts {java_hosts!r} != contract {expected_hosts!r}"
)

mjs_path = root / "../../id-explorer/player/club/iroh-relays.mjs"
mjs_text = mjs_path.read_text(encoding="utf-8")
mjs_match = re.search(
    r"export\s+const\s+relayHosts\s*=\s*Object\.freeze\(\s*\[([^\]]*)\]\s*\)",
    mjs_text,
    re.DOTALL,
)
assert mjs_match is not None, f"relayHosts array not found in {mjs_path}"
mjs_hosts = re.findall(r'"([^"]+)"', mjs_match.group(1))
assert mjs_hosts == expected_hosts, (
    f"iroh-relays.mjs relay hosts {mjs_hosts!r} != contract {expected_hosts!r}"
)

print(
    f"PASS: Iroh relay ping allowlist parity verified ({len(expected_hosts)} hosts across contract, HostedLinks.java, iroh-relays.mjs)"
)
PY
