#!/usr/bin/env python3
"""Condvar::wait loop and nested RwLock::read audit (#24736).

Two lexical checks over Rust sources:

- Bare ``Condvar::wait``: ``.wait(...)`` calls (excluding
  ``wait_while`` / ``wait_timeout``) with no ``while`` / ``loop``
  predicate loop in the preceding lines of the same function.
  Spurious wakeups make a bare wait incorrect unless the caller
  re-checks its predicate; ``wait_while`` is the preferred form.
- Nested ``RwLock::read()``: two or more ``.read()`` guard
  acquisitions in one function with no ``drop(`` between the first
  and second. Under a write-preferring (fair) lock a queued writer
  can deadlock the second read against the first guard.

Both are heuristic inventories (exit 0, counts printed) -- a human
assesses each listed site; ``--strict`` exits 1 on any bare wait.
Comments and string literals are blanked before matching. Vendor,
fixture and build-output trees are excluded.
"""

import re
import sys
from pathlib import Path

EXCLUDED_PARTS = {"vendor", "fixtures", "target", "node_modules"}

COMMENT_OR_STRING_RE = re.compile(r"//[^\n]*|/\*.*?\*/|\"(?:\\.|[^\"\\])*\"", re.DOTALL)
WAIT_RE = re.compile(r"\.wait\s*\(")
WAIT_WHILE_RE = re.compile(r"\.wait_while\s*\(")
WAIT_TIMEOUT_RE = re.compile(r"\.wait_timeout\s*\(")
READ_RE = re.compile(r"\.read\s*\(\s*\)")
FN_RE = re.compile(r"\bfn\s+[A-Za-z_][A-Za-z0-9_]*\s*(?:<[^>]*>)?\s*\(")
LOOP_RE = re.compile(r"\b(?:while|loop)\b")


def blank(text):
    return COMMENT_OR_STRING_RE.sub(lambda m: " " * len(m.group(0)), text)


def fn_spans(src):
    """(start, end) spans per fn, end at the next fn or EOF."""
    starts = [m.start() for m in FN_RE.finditer(src)]
    spans = []
    for i, start in enumerate(starts):
        end = starts[i + 1] if i + 1 < len(starts) else len(src)
        spans.append((start, end))
    return spans


def audit_source(path, text):
    src = blank(text)
    findings = []
    spans = fn_spans(src) or [(0, len(src))]
    for start, end in spans:
        body = src[start:end]
        for m in WAIT_RE.finditer(body):
            before = body[max(0, m.start() - 600) : m.start()]
            if not LOOP_RE.search(before):
                findings.append(
                    {
                        "path": str(path),
                        "kind": "bare-wait",
                        "offset": start + m.start(),
                    }
                )
        reads = [m.start() for m in READ_RE.finditer(body)]
        if len(reads) >= 2 and "drop(" not in body[reads[0] : reads[1]]:
            findings.append(
                {"path": str(path), "kind": "nested-read", "offset": start + reads[1]}
            )
    return {
        "findings": findings,
        "wait_while": len(WAIT_WHILE_RE.findall(src)),
        "wait_timeout": len(WAIT_TIMEOUT_RE.findall(src)),
        "wait_total": len(WAIT_RE.findall(src)),
    }


def audit_tree(root):
    findings, totals = [], {"wait_while": 0, "wait_timeout": 0, "wait_total": 0}
    for path in sorted(Path(root).rglob("*.rs")):
        if EXCLUDED_PARTS.intersection(path.parts):
            continue
        try:
            text = path.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        result = audit_source(path, text)
        findings.extend(result["findings"])
        for key in totals:
            totals[key] += result[key]
    return findings, totals


def main(argv):
    strict = "--strict" in argv
    roots = [a for a in argv[1:] if not a.startswith("--")] or ["."]
    findings, totals = [], {"wait_while": 0, "wait_timeout": 0, "wait_total": 0}
    for root in roots:
        found, counts = audit_tree(root)
        findings.extend(found)
        for key in totals:
            totals[key] += counts[key]
    bare = [f for f in findings if f["kind"] == "bare-wait"]
    nested = [f for f in findings if f["kind"] == "nested-read"]
    print("count condvar_wait=%d" % totals["wait_total"])
    print("count condvar_wait_while=%d" % totals["wait_while"])
    print("count condvar_wait_timeout=%d" % totals["wait_timeout"])
    print("count condvar_bare_wait=%d" % len(bare))
    print("count rwlock_nested_read_candidates=%d" % len(nested))
    for f in bare:
        print(
            "bare-wait %s: Condvar::wait without a predicate loop; "
            "prefer wait_while (#24736)" % f["path"]
        )
    for f in nested:
        print(
            "nested-read %s: second RwLock::read() with the first "
            "guard still live (#24736)" % f["path"]
        )
    return 1 if strict and bare else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
