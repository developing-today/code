#!/usr/bin/env python3
"""Audit Cursor::new call sites for offset-0 overwrite risk (#25874).

``Cursor::new(vec)`` starts at position 0.  Wrapping a non-empty
``Vec<u8>`` and then writing through the cursor overwrites the
existing bytes from the start instead of appending -- correct only
when that is intended, or when the code seeks to the end first
(``SeekFrom::End(0)`` / ``set_position(len)``).  This audit inventories
call sites and flags the ones where a possibly-non-empty buffer is
wrapped with no nearby seek-to-end, so a human can confirm intent.

Read-only cursors over references (``Cursor::new(&bytes)``) cannot be
written through, and empty / zero-filled buffers have nothing to
overwrite; both are counted as fine.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

EMPTY_PATTERNS = (
    re.compile(r"^Vec::new\(\)$"),
    re.compile(r"^vec!\[\s*\]$"),
    re.compile(r"^Vec::with_capacity\(.*\)$", re.S),
    re.compile(r"^String::new\(\)$"),
    re.compile(r'^b""$'),
    re.compile(r'^""$'),
    re.compile(r"^bytes::BytesMut::new\(\)$"),
)
ZERO_FILLED = re.compile(r"^vec!\[0(u8)?\s*;\s*.+\]$", re.S)
SEEK_TO_END = re.compile(
    r"SeekFrom::End\(\s*0\s*\)|set_position\(.*len\(\)|seek\(SeekFrom::End"
)
CURSOR_NEW = re.compile(r"Cursor::new\(")


def classify_argument(arg: str) -> str:
    """Classify the buffer handed to Cursor::new.

    Returns one of: empty, zero-filled, reference, unknown.
    ``unknown`` means the buffer may already hold data.
    """
    text = arg.strip()
    if text.startswith("&"):
        return "reference"
    if any(p.match(text) for p in EMPTY_PATTERNS):
        return "empty"
    if ZERO_FILLED.match(text):
        return "zero-filled"
    return "unknown"


def _extract_argument(text: str, start: int) -> str:
    """Return the balanced-paren argument starting just after '('."""
    depth = 1
    i = start
    in_str = False
    while i < len(text) and depth:
        ch = text[i]
        if in_str:
            if ch == "\\":
                i += 1
            elif ch == '"':
                in_str = False
        elif ch == '"':
            in_str = True
        elif ch in "([{":
            depth += 1
        elif ch in ")]}":
            depth -= 1
            if depth == 0:
                return text[start:i]
        i += 1
    return text[start:]


def scan_source(text: str, path: str = "<memory>") -> dict:
    """Scan one Rust source file; return counts and candidate sites."""
    counts = {
        "empty": 0,
        "zero-filled": 0,
        "reference": 0,
        "seek-to-end": 0,
        "candidate": 0,
    }
    candidates = []
    lines = text.splitlines()
    for match in CURSOR_NEW.finditer(text):
        arg = _extract_argument(text, match.end())
        kind = classify_argument(arg)
        if kind != "unknown":
            counts[kind] += 1
            continue
        line_no = text.count("\n", 0, match.start()) + 1
        window = "\n".join(lines[line_no - 1 : line_no + 5])
        if SEEK_TO_END.search(window):
            counts["seek-to-end"] += 1
        else:
            counts["candidate"] += 1
            candidates.append(
                {
                    "path": path,
                    "line": line_no,
                    "argument": " ".join(arg.split())[:80],
                }
            )
    return {"counts": counts, "candidates": candidates}


def scan_paths(roots: list[str]) -> dict:
    totals = {
        "empty": 0,
        "zero-filled": 0,
        "reference": 0,
        "seek-to-end": 0,
        "candidate": 0,
    }
    candidates: list[dict] = []
    files = 0
    for root in roots:
        base = Path(root)
        paths = [base] if base.is_file() else sorted(base.rglob("*.rs"))
        for path in paths:
            try:
                text = path.read_text(encoding="utf-8", errors="replace")
            except OSError:
                continue
            files += 1
            result = scan_source(text, str(path))
            for key, value in result["counts"].items():
                totals[key] += value
            candidates.extend(result["candidates"])
    return {"files": files, "counts": totals, "candidates": candidates}


def main(argv: list[str]) -> int:
    roots = argv[1:] or ["pkgs"]
    result = scan_paths(roots)
    c = result["counts"]
    print(
        "rust_cursor_audit: files={files} empty={empty} "
        "zero_filled={zero} reference={ref} seek_to_end={seek} "
        "candidates={cand}".format(
            files=result["files"],
            empty=c["empty"],
            zero=c["zero-filled"],
            ref=c["reference"],
            seek=c["seek-to-end"],
            cand=c["candidate"],
        )
    )
    for site in result["candidates"][:20]:
        print(
            f"  candidate {site['path']}:{site['line']} Cursor::new({site['argument']})"
        )
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
