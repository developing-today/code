#!/usr/bin/env python3
"""Audit Roc apps for private seeded-RNG copies (#26099).

Apps should deal through the shared id-rng package (`import rng.Rng`,
`Rng.step` / `Rng.park_miller_draw`) instead of carrying a private
xorshift transition. A private copy is recognised by either:

  - a definition named `xorshift`, or
  - the xorshift64 shift triple (13/7/17) applied with bitwise_xor
    on nearby lines (the transition itself, whatever it is named).

Ordinary bitwise_xor hashing (commitments, checksums) without the
shift triple is not counted. Scans .roc files under the given root
(default pkgs/id/apps), skipping target/ and .git/. Also reports how
many files import the shared package, so migration progress is
visible in one run. Exit 0 always: this is an audit, not a gate --
the remaining no-zero-recovery copies change behaviour if moved
blindly and are tracked on #26099.
"""

import os
import re
import sys
from pathlib import Path

NAMED = re.compile(r"^\s*xorshift\s*[:=]", re.MULTILINE)
SHIFTS = [
    re.compile(r"shift_left\([^)]*,\s*13\)|<<\s*13\b"),
    re.compile(r"shift_right\([^)]*,\s*7\)|>>\s*7\b"),
    re.compile(r"shift_left\([^)]*,\s*17\)|<<\s*17\b"),
]
SHARED_IMPORT = re.compile(r"^\s*import\s+rng\.Rng\b", re.MULTILINE)
SKIP_DIRS = {".git", "target", "node_modules"}


def scan_text(text):
    """Return list of (category, lineno, line) private-copy hits."""
    hits = []
    lines = text.splitlines()
    for match in NAMED.finditer(text):
        lineno = text.count("\n", 0, match.start()) + 1
        hits.append(("named_xorshift", lineno, lines[lineno - 1].strip()))
    if "bitwise_xor" in text and all(p.search(text) for p in SHIFTS):
        for lineno, line in enumerate(lines, 1):
            if "bitwise_xor" in line and (
                "shift" in line or "<<" in line or ">>" in line
            ):
                hits.append(("xorshift_transition", lineno, line.strip()))
                break
    return hits


def scan_tree(root):
    root = Path(root)
    results = []
    shared = 0
    paths = []
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = [d for d in dirnames if d not in SKIP_DIRS]
        paths.extend(Path(dirpath) / f for f in filenames if f.endswith(".roc"))
    for path in sorted(paths):
        try:
            text = path.read_text(errors="replace")
        except OSError:
            continue
        if SHARED_IMPORT.search(text):
            shared += 1
        for name, lineno, line in scan_text(text):
            results.append((name, str(path.relative_to(root)), lineno, line))
    return results, shared


def main(argv):
    root = argv[1] if len(argv) > 1 else "pkgs/id/apps"
    results, shared = scan_tree(root)
    counts = {"named_xorshift": 0, "xorshift_transition": 0}
    for name, path, lineno, line in results:
        counts[name] += 1
        print(f"{name} {path}:{lineno}: {line}")
    for name in sorted(counts):
        print(f"count {name}={counts[name]}")
    print(f"count shared_rng_import={shared}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
