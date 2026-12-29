#!/usr/bin/env python3
"""FFI callback unwinding audit (#26942).

Classifies every ``extern "C"`` / ``extern "C-unwind"`` site in Rust
sources:

- definitions (``extern "C" fn name(...) { ... }``): Rust code called
  from foreign frames. A panic unwinding out of an ``extern "C"``
  definition is undefined behaviour (in practice it aborts); the body
  must either be panic-free, wrap its work in ``catch_unwind``, or the
  ABI must be ``extern "C-unwind"`` with a foreign caller prepared to
  unwind through its frames.
- declarations inside ``extern "C" { ... }`` blocks: foreign functions
  Rust calls; unwinding *into* Rust through them needs ``C-unwind``.
- callback fn-pointer types (``extern "C" fn(...)``): the ABI a
  registered callback will be invoked with.

Definitions whose body contains panic-capable constructs (``panic!``,
``unwrap``, ``expect``, ``unreachable!``, ``todo!``, ``unimplemented!``)
without ``catch_unwind`` are reported as unguarded. The default run is
an inventory (exit 0, counts printed); ``--strict`` exits 1 when any
unguarded definition exists, for use once the tree is clean.

Lexical, not a parser: line/block comments are stripped (string
literals are kept, the ABI names live in them). Vendor, fixture and
build-output trees are excluded.
"""

import re
import sys
from pathlib import Path

EXCLUDED_PARTS = {"vendor", "fixtures", "target", "node_modules"}

COMMENT_RE = re.compile(r"//[^\n]*|/\*.*?\*/", re.DOTALL)
DEF_RE = re.compile(
    r'(?:unsafe\s+)?extern\s+"(C-unwind|C)"\s+fn\s+([A-Za-z_][A-Za-z0-9_]*)'
    r"\s*(?:<[^>]*>)?\s*\("
)
BLOCK_RE = re.compile(r'(?:unsafe\s+)?extern\s+"(C-unwind|C)"\s*\{')
DECL_RE = re.compile(r"fn\s+([A-Za-z_][A-Za-z0-9_]*)\s*(?:<[^>]*>)?\s*\(")
CALLBACK_RE = re.compile(r'(?:unsafe\s+)?extern\s+"(C-unwind|C)"\s+fn\s*\(')
PANIC_RE = re.compile(
    r"\bpanic!\s*\(|\.unwrap\s*\(|\.expect\s*\(|\bunreachable!\s*\("
    r"|\btodo!\s*\(|\bunimplemented!\s*\("
)


def strip_comments(text):
    return COMMENT_RE.sub(lambda m: " " * len(m.group(0)), text)


def brace_body(text, open_index):
    """Return the brace-matched body starting at text[open_index] == '{'."""
    depth = 0
    for i in range(open_index, len(text)):
        if text[i] == "{":
            depth += 1
        elif text[i] == "}":
            depth -= 1
            if depth == 0:
                return text[open_index : i + 1]
    return text[open_index:]


def audit_source(path, text):
    """Return a list of site dicts for one Rust source file."""
    src = strip_comments(text)
    sites = []
    block_spans = []
    for m in BLOCK_RE.finditer(src):
        body = brace_body(src, m.end() - 1)
        block_spans.append((m.start(), m.start() + len(body)))
        for d in DECL_RE.finditer(body):
            sites.append(
                {
                    "path": str(path),
                    "kind": "declaration",
                    "abi": m.group(1),
                    "name": d.group(1),
                    "unguarded": False,
                }
            )
    for m in DEF_RE.finditer(src):
        if any(start <= m.start() < end for start, end in block_spans):
            continue
        brace = src.find("{", m.end())
        semi = src.find(";", m.end())
        if brace == -1 or (semi != -1 and semi < brace):
            continue  # declaration without a body
        body = brace_body(src, brace)
        unguarded = (
            m.group(1) == "C"
            and PANIC_RE.search(body) is not None
            and "catch_unwind" not in body
        )
        sites.append(
            {
                "path": str(path),
                "kind": "definition",
                "abi": m.group(1),
                "name": m.group(2),
                "unguarded": unguarded,
            }
        )
    for m in CALLBACK_RE.finditer(src):
        sites.append(
            {
                "path": str(path),
                "kind": "callback-type",
                "abi": m.group(1),
                "name": "",
                "unguarded": False,
            }
        )
    return sites


def audit_tree(root):
    sites = []
    for path in sorted(Path(root).rglob("*.rs")):
        if EXCLUDED_PARTS.intersection(path.parts):
            continue
        try:
            text = path.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        sites.extend(audit_source(path, text))
    return sites


def main(argv):
    strict = "--strict" in argv
    roots = [a for a in argv[1:] if not a.startswith("--")] or ["."]
    sites = []
    for root in roots:
        sites.extend(audit_tree(root))
    defs = [s for s in sites if s["kind"] == "definition"]
    decls = [s for s in sites if s["kind"] == "declaration"]
    callbacks = [s for s in sites if s["kind"] == "callback-type"]
    unguarded = [s for s in defs if s["unguarded"]]
    print("count ffi_definitions=%d" % len(defs))
    print(
        "count ffi_definitions_c_unwind=%d"
        % sum(1 for s in defs if s["abi"] == "C-unwind")
    )
    print("count ffi_declarations=%d" % len(decls))
    print(
        "count ffi_declarations_c_unwind=%d"
        % sum(1 for s in decls if s["abi"] == "C-unwind")
    )
    print("count ffi_callback_types=%d" % len(callbacks))
    print("count ffi_unguarded_definitions=%d" % len(unguarded))
    for s in unguarded:
        print(
            'unguarded %s: extern "C" fn %s may panic across the '
            "FFI boundary without catch_unwind (#26942)" % (s["path"], s["name"])
        )
    return 1 if strict and unguarded else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
