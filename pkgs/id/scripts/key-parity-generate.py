#!/usr/bin/env python3
"""Generate the Roc parity expects for kitty-disambiguate-v1 (#787 Slice D).

Reads the shared corpus (doc/kitty-disambiguate-v1-fixtures.json) and
appends one generated `expect` per case to a copy of the real
examples/roc-world/Key.roc: the fixture's terminal bytes must decode
under the actual Roc `Key.parse_events` to the corpus's expected rich
events, and — for cases carrying a `browser` field — the browser
encoder's bytes for the same keystroke must decode to the same events.
This is a generator, not a second decoder: every verdict comes from
running the compiled Roc module (see scripts/key-parity-test.sh).

Usage: key-parity-generate.py FIXTURES_JSON KEY_ROC OUTPUT_ROC

Generated expects compare through a `parity_events` projection that
zeroes the `source` field of each decoded event: `source` records
which byte form produced the event (a terminal's alternate form and
the browser's canonical form for one keystroke differ there by
design), while parity is equality of key + modifiers + kind — plus
the full payload of `EventUnknown`, which is semantic.
"""

import datetime
import json
import os
import stat
import sys

MIN_CASES = 40
MIN_BROWSER_CASES = 20

# The exact Modifier / NamedKey variants of examples/roc-world/Key.roc.
# Fixture values are spliced into generated Roc code, so anything outside
# these sets is refused rather than interpolated.
MODIFIERS = {"Shift", "Alt", "Control", "Super", "Hyper", "Meta", "CapsLock", "NumLock"}
NAMED_KEYS = {
    "Enter", "Tab", "Backspace", "Escape", "Insert", "Delete", "Up", "Down",
    "Left", "Right", "Home", "End", "PageUp", "PageDown",
    *(f"F{number}" for number in range(1, 13)),
}


def refuse(message: str) -> None:
    raise SystemExit(f"key-parity-generate: {message}")


def _object_no_duplicates(pairs: list) -> dict:
    obj = {}
    for key, value in pairs:
        if key in obj:
            refuse(f"duplicate JSON key in corpus: {key!r}")
        obj[key] = value
    return obj


def _require_regular_file(path, what: str) -> None:
    # Opening a FIFO blocks until a writer appears; a non-regular
    # input is a fixture defect, refused before any open.
    if not isinstance(path, (str, os.PathLike)):
        refuse(f"cannot read {what} {path!r}: expected a filesystem path")
    try:
        mode = os.stat(path).st_mode
    except (OSError, ValueError) as exc:
        # ValueError: a NUL-bearing path; repr keeps a newline/ANSI/
        # surrogateescape path from forging extra diagnostic lines.
        refuse(f"cannot read {what} {path!r}: {exc!r}")
    if not stat.S_ISREG(mode):
        refuse(f"cannot read {what} {path!r}: not a regular file")


def _refuse_non_regular_output(path) -> None:
    # An existing FIFO output blocks forever on open("w"); a new path
    # or an existing regular file (the usual overwrite) is fine.
    try:
        mode = os.stat(path).st_mode
    except ValueError as exc:
        refuse(f"cannot write output {path!r}: {exc!r}")
    except OSError:
        return
    if not stat.S_ISREG(mode):
        refuse(f"cannot write output {path!r}: not a regular file")


def load_corpus(path: str):
    # Malformed corpora must refuse cleanly, never traceback: duplicate
    # keys are ambiguous (json.load would silently keep the last), and
    # unreadable / non-UTF-8 / non-JSON / deeply nested input is a
    # corpus defect, not a generator crash. A huge-digit integer makes
    # json.load raise a plain ValueError (int-conversion limit), not
    # JSONDecodeError, so ValueError is converted too.
    _require_regular_file(path, "corpus")
    try:
        with open(path, encoding="utf-8") as fh:
            return json.load(fh, object_pairs_hook=_object_no_duplicates)
    except SystemExit:
        raise
    except (OSError, UnicodeDecodeError, ValueError,
            RecursionError) as exc:
        refuse(f"cannot read corpus {path!r}: {exc!r}")


def roc_str(value: str) -> str:
    if not isinstance(value, str):
        refuse(f"expected a string fixture value, found {type(value).__name__}")
    out = []
    for index, ch in enumerate(value):
        code = ord(ch)
        if 0xD800 <= code <= 0xDFFF:
            refuse("fixture string contains a lone surrogate")
        if ch == "\\":
            out.append("\\\\")
        elif ch == '"':
            out.append('\\"')
        elif ch == "\n":
            out.append("\\n")
        elif ch == "\r":
            out.append("\\r")
        elif ch == "\t":
            out.append("\\t")
        elif code < 0x20 or code == 0x7F:
            out.append(f"\\u({code:x})")
        elif ch == "$" and value[index + 1:index + 2] in ("{", "("):
            # Roc string interpolation is ${...} in this dialect (and $(...)
            # in classic Roc): a fixture value must
            # stay literal text, never a live interpolation expression.
            out.append("\\u(24)")
        else:
            out.append(ch)
    return '"' + "".join(out) + '"'


def event_expr(event: dict) -> str:
    if not isinstance(event, dict) or set(event) not in ({"unknown"}, {"press"}):
        refuse(f"event must carry exactly one of unknown/press: {event!r}")
    if "unknown" in event:
        if not isinstance(event["unknown"], str) or not event["unknown"]:
            refuse(f"unknown payload must be a non-empty string: {event['unknown']!r}")
        return f"EventUnknown({roc_str(event['unknown'])})"
    press = event["press"]
    if not isinstance(press, dict) or set(press) != {"key", "modifiers", "kind"}:
        refuse(f"press event must carry exactly key/modifiers/kind: {press!r}")
    if press["kind"] != "Press":
        refuse(f"unsupported event kind in corpus: {press['kind']!r}")
    names = press["modifiers"]
    if not isinstance(names, list) or any(not isinstance(name, str) or name not in MODIFIERS for name in names):
        refuse(f"modifiers must be a list of known modifier names: {names!r}")
    if len(set(names)) != len(names):
        refuse(f"duplicate modifiers in corpus: {names!r}")
    modifiers = "[" + ", ".join(names) + "]"
    key = press["key"]
    if not isinstance(key, dict) or set(key) not in ({"named"}, {"scalar"}):
        refuse(f"key must carry exactly one of named/scalar: {key!r}")
    if "named" in key:
        if not isinstance(key["named"], str) or key["named"] not in NAMED_KEYS:
            refuse(f"unknown named key in corpus: {key['named']!r}")
        return f"Key.event_named(Named{key['named']}, {modifiers}, \"\")"
    if not isinstance(key["scalar"], str) or len(key["scalar"]) != 1:
        refuse(f"scalar key must be exactly one character: {key['scalar']!r}")
    return f"Key.event_scalar({roc_str(key['scalar'])}, {modifiers}, \"\")"


def expected_expr(events: list) -> str:
    if not isinstance(events, list) or not events:
        refuse(f"expected must be a non-empty list of events: {events!r}")
    return "[" + ", ".join(event_expr(e) for e in events) + "]"


PROJECTION = """
# Parity projection (#787 Slice D): decode with the real parse_events,
# then zero each event's `source` (the byte form that produced it).
# Parity compares key + modifiers + kind, and EventUnknown payloads.
parity_events : Str -> List(KeyEvent)
parity_events = |text|
    List.map(
        Key.parse_events(text),
        |ev|
            match ev {
                KeyEvent(r) => KeyEvent({ key: r.key, modifiers: r.modifiers, kind: r.kind, source: "" })
                EventUnknown(s) => EventUnknown(s)
            },
    )
"""

# Corpus metadata is part of the oracle's identity: a wrong profile or
# a corrupted projection_cases list must refuse, not be silently
# ignored while the cases still generate.
_METADATA_STRINGS = ("profile", "spec", "spec_verified", "design",
                     "implementation", "note")


def validate_corpus_metadata(corpus: dict) -> None:
    for field in _METADATA_STRINGS:
        if field in corpus and (not isinstance(corpus[field], str)
                                 or not corpus[field]):
            refuse(f"corpus {field} must be a non-empty string: "
                   f"{corpus[field]!r}")
    if "profile" in corpus and corpus["profile"] != "kitty-disambiguate-v1":
        refuse(f"corpus profile must be kitty-disambiguate-v1: "
               f"{corpus['profile']!r}")
    if "spec_verified" in corpus:
        try:
            datetime.date.fromisoformat(corpus["spec_verified"])
        except ValueError:
            refuse(f"corpus spec_verified must be an ISO date: "
                   f"{corpus['spec_verified']!r}")
    if "projection_cases" not in corpus:
        return
    projection = corpus["projection_cases"]
    if not isinstance(projection, list) or not projection:
        refuse(f"corpus projection_cases must be a non-empty list: "
               f"{projection!r}")
    names = set()
    for case in projection:
        if not isinstance(case, dict) \
                or set(case) != {"name", "event", "legacy"}:
            refuse(f"projection case must carry exactly name/event/legacy: "
                   f"{case!r}")
        if not isinstance(case["name"], str) or not case["name"]:
            refuse(f"projection case name must be a non-empty string: "
                   f"{case['name']!r}")
        if case["name"] in names:
            refuse(f"duplicate projection case name: {case['name']!r}")
        names.add(case["name"])
        event_expr(case["event"])  # same validation as case events
        legacy = case["legacy"]
        if not isinstance(legacy, dict) or "tag" not in legacy \
                or not set(legacy) <= {"tag", "value"}:
            refuse(f"projection legacy must carry tag and optional value: "
                   f"{legacy!r}")
        if not isinstance(legacy["tag"], str) or not legacy["tag"]:
            refuse(f"projection legacy tag must be a non-empty string: "
                   f"{legacy['tag']!r}")
        if "value" in legacy and not isinstance(legacy["value"], str):
            refuse(f"projection legacy value must be a string: "
                   f"{legacy['value']!r}")


def main() -> None:
    if len(sys.argv) != 4:
        raise SystemExit("usage: key-parity-generate.py FIXTURES_JSON KEY_ROC OUTPUT_ROC")
    fixtures_path, key_path, out_path = sys.argv[1:4]
    corpus = load_corpus(fixtures_path)
    if not isinstance(corpus, dict) or not isinstance(corpus.get("cases"), list) \
            or not set(corpus) <= {"cases", "profile", "spec", "spec_verified",
                                   "design", "implementation", "note",
                                   "projection_cases"}:
        refuse("corpus must be an object carrying a cases list and no "
               "keys besides the checked-in corpus metadata")
    validate_corpus_metadata(corpus)
    cases = corpus["cases"]
    if len(cases) < MIN_CASES:
        raise SystemExit(
            f"key-parity-generate: corpus shrank to {len(cases)} cases "
            f"(< {MIN_CASES}); refusing to run a weakened oracle"
        )
    lines = []
    browser_cases = 0
    for case in cases:
        if not isinstance(case, dict) or "input" not in case or "expected" not in case \
                or not set(case) <= {"name", "input", "expected", "browser"}:
            refuse(f"case must be an object carrying input/expected "
                   f"and no keys besides name/browser: {case!r}")
        if "name" in case and not isinstance(case["name"], str):
            refuse(f"case name must be a string: {case['name']!r}")
        lines.append(
            f"expect parity_events({roc_str(case['input'])}) "
            f"== {expected_expr(case['expected'])}"
        )
        browser = case.get("browser")
        if browser is not None and (
            not isinstance(browser, dict) or "bytes" not in browser
            or not set(browser) <= {"bytes", "key", "altKey", "ctrlKey",
                                    "shiftKey", "metaKey"}
        ):
            refuse(f"browser must be an object carrying bytes and no keys "
                   f"besides key/altKey/ctrlKey/shiftKey/metaKey: {browser!r}")
        if isinstance(browser, dict):
            if "key" in browser and not isinstance(browser["key"], str):
                refuse(f"browser key must be a string: {browser['key']!r}")
            for flag in ("altKey", "ctrlKey", "shiftKey", "metaKey"):
                if flag in browser and type(browser[flag]) is not bool:
                    refuse(f"browser {flag} must be a bool: {browser[flag]!r}")
        if browser:
            browser_cases += 1
            lines.append(
                f"expect parity_events({roc_str(browser['bytes'])}) "
                f"== {expected_expr(case['expected'])}"
            )
    if browser_cases < MIN_BROWSER_CASES:
        raise SystemExit(
            f"key-parity-generate: only {browser_cases} browser cases "
            f"(< {MIN_BROWSER_CASES}); refusing to run a weakened oracle"
        )
    _require_regular_file(key_path, "Roc source")
    _refuse_non_regular_output(out_path)
    try:
        with open(key_path, encoding="utf-8") as fh:
            source = fh.read()
        with open(out_path, "w", encoding="utf-8") as fh:
            fh.write(source)
            fh.write("\n# --- generated parity expects: kitty-disambiguate-v1 corpus (#787 Slice D) ---")
            fh.write(PROJECTION)
            fh.write("\n".join(lines))
            fh.write("\n")
    except (OSError, UnicodeDecodeError) as exc:
        refuse(f"cannot read/write Roc source: {exc!r}")
    print(
        f"key-parity-generate: {len(cases)} terminal cases, "
        f"{browser_cases} browser cases -> {out_path!r}"
    )


if __name__ == "__main__":
    main()
