#!/usr/bin/env python3
"""Audit code for identifier-bound person-name identifiers (#13507).

The prose sweep replaced person-name references with role terms; the
names below survive because they are literal code identifiers or
quoted runtime/persisted strings. Renaming them needs alias/migration
per name, never a blind swap, so this audit only inventories sites:

  - needs_drew / drew_decision   field, module and payload names
  - drew-cli                     CLI identity name
  - Needs-drew / needs-drew      payload label spellings
  - "awaiting drew"              quoted runtime phrase
  - "drew"                       quoted stored enum / bridge address
                                 (bare `drew` in prose or identifiers
                                 like `withdrew` is not counted)

Scans code extensions, skipping doc/, book/, target/, node_modules/
and .git/. Prints one line per site plus a summary count per
category. Exit 0 always: this is an audit, not a gate.
"""

import os
import re
import sys
from pathlib import Path

PATTERNS = {
    "needs_drew": re.compile(r"\bneeds_drew\b"),
    "drew_decision": re.compile(r"\bdrew_decision\b"),
    "drew_cli": re.compile(r"\bdrew-cli\b"),
    "needs_drew_label": re.compile(r"\b[Nn]eeds-drew\b"),
    "awaiting_drew": re.compile(r"awaiting drew\b"),
    "quoted_drew": re.compile(r'"drew"'),
}
SKIP_DIRS = {".git", "target", "doc", "book", "node_modules"}
CODE_EXTS = {
    ".rs",
    ".ts",
    ".tsx",
    ".js",
    ".mjs",
    ".roc",
    ".py",
    ".nix",
    ".toml",
    ".json",
    ".yml",
    ".yaml",
}


def scan_text(text):
    hits = []
    for lineno, line in enumerate(text.splitlines(), 1):
        for name, pat in PATTERNS.items():
            if pat.search(line):
                hits.append((name, lineno, line.strip()))
    return hits


def scan_tree(root):
    root = Path(root)
    results = []
    paths = []
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = [d for d in dirnames if d not in SKIP_DIRS]
        paths.extend(
            Path(dirpath) / f for f in filenames if Path(f).suffix in CODE_EXTS
        )
    for path in sorted(paths):
        try:
            text = path.read_text(errors="replace")
        except OSError:
            continue
        for name, lineno, line in scan_text(text):
            results.append((name, str(path.relative_to(root)), lineno, line))
    return results


def main(argv):
    root = argv[1] if len(argv) > 1 else "."
    results = scan_tree(root)
    counts = {name: 0 for name in PATTERNS}
    for name, path, lineno, line in results:
        counts[name] += 1
        print(f"{name} {path}:{lineno}: {line}")
    for name in sorted(counts):
        print(f"count {name}={counts[name]}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
