#!/usr/bin/env python3
"""Generate the Roc parity expects for the primary-mode painter (#14936).

Reads the shared frame fixtures (test-data/paint-primary-fixtures.json)
and appends two generated `expect`s per case to a copy of the real
examples/roc-world/Term.roc: the fixture's prev/next frames — built by
folding the case's put-text writes over Screen.new, in the same shape
Term.roc's own expects use — must satisfy

    Term.paint_primary(prev, next) == <pinned transition bytes>
    Term.paint_primary_full(next)  == <pinned full-repaint bytes>

The same fixtures pin the host-side Rust painter
(ScreenSurface::paint_primary in crates/id-core), so the Roc contract
and the Rust implementation cannot drift: a byte change on either side
fails one of the two oracles. This is a generator, not a second
painter: every verdict comes from running the compiled Roc module
(see scripts/term-parity-test.sh).

Usage: term-parity-generate.py FIXTURES_JSON TERM_ROC OUTPUT_ROC
"""

import json
import os
import stat
import sys

MIN_CASES = 10


def refuse(message: str) -> None:
    raise SystemExit(f"term-parity-generate: {message}")


def _object_no_duplicates(pairs: list) -> dict:
    obj = {}
    for key, value in pairs:
        if key in obj:
            refuse(f"duplicate JSON key in fixtures: {key!r}")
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


def load_fixtures(path: str):
    # Malformed fixtures must refuse cleanly, never traceback: duplicate
    # keys are ambiguous (json.load would silently keep the last), and
    # unreadable / non-UTF-8 / non-JSON / deeply nested input is a
    # fixture defect, not a generator crash. A huge-digit integer makes
    # json.load raise a plain ValueError (int-conversion limit), not
    # JSONDecodeError, so ValueError is converted too.
    _require_regular_file(path, "fixtures")
    try:
        with open(path, encoding="utf-8") as fh:
            return json.load(fh, object_pairs_hook=_object_no_duplicates)
    except SystemExit:
        raise
    except (OSError, UnicodeDecodeError, ValueError,
            RecursionError) as exc:
        refuse(f"cannot read fixtures {path!r}: {exc!r}")


def require_int(value, field: str, low: int, high: int) -> int:
    # Fixture numbers are spliced into generated Roc code; only a plain
    # bounded int may pass (bool is an int subclass and is refused).
    if type(value) is not int or not low <= value <= high:
        refuse(f"{field} must be an int in {low}..{high}: {value!r}")
    return value


def roc_str(value: str) -> str:
    if not isinstance(value, str):
        refuse(f"expected a string fixture value, found {type(value).__name__}")
    out = []
    for index, ch in enumerate(value):
        code = ord(ch)
        if ch == "$" and value[index + 1 : index + 2] in ("{", "("):
            # Roc string interpolation (${...} in this codebase's dialect):
            # a literal ${ in fixture data must not splice an expression
            # into the generated expect.
            out.append("\\u(24)")
            continue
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
        else:
            out.append(ch)
    return '"' + "".join(out) + '"'


def frame_expr(width: int, height: int, writes: list) -> str:
    width = require_int(width, "width", 1, 4096)
    height = require_int(height, "height", 1, 4096)
    if not isinstance(writes, list):
        refuse(f"frame writes must be a list: {writes!r}")
    expr = f"Screen.new({width}, {height})"
    for write in writes:
        if not isinstance(write, dict) or not {"x", "y", "text"} <= set(write) \
                or not set(write) <= {"x", "y", "text", "fg", "bg", "bold"}:
            refuse(f"write must carry x/y/text and only fg/bg/bold besides: {write!r}")
        bold_value = write.get("bold", False)
        if type(bold_value) is not bool:
            refuse(f"bold must be a bool: {bold_value!r}")
        bold = "Bool.True" if bold_value else "Bool.False"
        fg = require_int(write.get("fg", 0), "fg", 0, 255)
        bg = require_int(write.get("bg", 0), "bg", 0, 255)
        style = f"{{ fg: {fg}, bg: {bg}, bold: {bold} }}"
        x = require_int(write["x"], "x", 0, 100000)
        y = require_int(write["y"], "y", 0, 100000)
        expr = (
            f"Screen.put_text({expr}, {x}, {y}, "
            f"{roc_str(write['text'])}, {style})"
        )
    return expr


def main() -> None:
    if len(sys.argv) != 4:
        raise SystemExit("usage: term-parity-generate.py FIXTURES_JSON TERM_ROC OUTPUT_ROC")
    fixtures_path, term_path, out_path = sys.argv[1:4]
    corpus = load_fixtures(fixtures_path)
    if not isinstance(corpus, dict) or not isinstance(corpus.get("cases"), list) \
            or not set(corpus) <= {"cases", "comment"}:
        refuse("fixtures must be an object carrying a cases list "
               "and no keys besides comment")
    if "comment" in corpus and not isinstance(corpus["comment"], str):
        refuse(f"comment must be a string: {corpus['comment']!r}")
    cases = corpus["cases"]
    if len(cases) < MIN_CASES:
        raise SystemExit(
            f"term-parity-generate: corpus shrank to {len(cases)} cases "
            f"(< {MIN_CASES}); refusing to run a weakened oracle"
        )
    lines = []
    for case in cases:
        if not isinstance(case, dict) \
                or not {"width", "height", "prev", "next", "paint", "full"} <= set(case) \
                or not set(case) <= {"name", "width", "height", "prev", "next",
                                     "paint", "full", "next_width", "next_height"}:
            refuse(f"case must carry width/height/prev/next/paint/full "
                   f"and no keys besides name/next_width/next_height: {case!r}")
        if "name" in case and not isinstance(case["name"], str):
            refuse(f"case name must be a string: {case['name']!r}")
        prev = frame_expr(case["width"], case["height"], case["prev"])
        next_frame = frame_expr(
            case.get("next_width", case["width"]),
            case.get("next_height", case["height"]),
            case["next"],
        )
        lines.append(
            f"expect Term.paint_primary({prev}, {next_frame}) == {roc_str(case['paint'])}"
        )
        lines.append(
            f"expect Term.paint_primary_full({next_frame}) == {roc_str(case['full'])}"
        )
    _require_regular_file(term_path, "Roc source")
    _refuse_non_regular_output(out_path)
    try:
        with open(term_path, encoding="utf-8") as fh:
            source = fh.read()
        with open(out_path, "w", encoding="utf-8") as fh:
            fh.write(source)
            fh.write("\n# --- generated parity expects: paint-primary fixtures (#14936) ---\n")
            fh.write("\n".join(lines))
            fh.write("\n")
    except (OSError, UnicodeDecodeError) as exc:
        refuse(f"cannot read/write Roc source: {exc!r}")
    print(f"term-parity-generate: {len(cases)} cases -> {out_path!r}")


if __name__ == "__main__":
    main()
