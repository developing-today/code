#!/usr/bin/env python3
"""Audit code for retired sensitivity-ladder identifiers (#13506).

Canonical ladder: public < internal < private < sensitive.
Retired spellings: shareable / personal / local-only / secret-bearing,
with Rust-style variants Shareable / Personal / LocalOnly / SecretBearing.

`personal`/`Personal` are ordinary English and common identifiers, so
they are only counted when they appear as a Sensitivity variant
(`Sensitivity::Personal` or a serde rename of "personal" next to a
sensitivity marker on the same line). The unambiguous retired names
are counted wherever they appear in code files.

Scans code extensions, skipping doc/, book/, target/, node_modules/
and .git/ (prose is the companion sweep's surface, not this rename).
Prints one line per site plus a summary count per category.
Exit 0 always: this is an audit, not a gate, because legacy serde /
stored spellings are deliberately preserved during migration.
"""

import os
import re
import sys
from pathlib import Path

PATTERNS = {
    "retired_variant": re.compile(r"\b(?:Shareable|LocalOnly|SecretBearing)\b"),
    "retired_spelling": re.compile(r"\b(?:shareable|local-only|secret-bearing)\b"),
    "retired_personal_variant": re.compile(
        r"Sensitivity::Personal\b|\"personal\"\s*=>\s*Sensitivity|Sensitivity[^\n]*\"personal\""
    ),
}
SKIP_DIRS = {".git", "target", "doc", "book", "node_modules"}
CODE_EXTS = {".rs", ".ts", ".tsx", ".js", ".mjs", ".roc", ".py", ".nix", ".toml"}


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
