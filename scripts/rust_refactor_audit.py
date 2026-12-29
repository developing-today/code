#!/usr/bin/env python3
"""Audit Rust sources for the refactor sites tracked by #27038/#27064/#27091.

Scans .rs files (excluding doc/, target/ and .git/) for:
  - cfg_if! macro use            (#27038: migrate to core::cfg_select!)
  - manual C-string construction (#27064: CStr::from_bytes_with_nul[_unchecked]
                                  and CString::new with a string literal;
                                  CString::new on runtime data is not a
                                  c-string-literal candidate and is ignored)
  - crate limit attributes       (#27091: #![recursion_limit] /
                                  #![type_length_limit] overrides; method or
                                  constant names containing those words are
                                  not crate attributes and are ignored)

Prints one line per site plus a summary count per category. Exit 0 always:
this is an audit, not a gate.
"""

import os
import re
import sys
from pathlib import Path

PATTERNS = {
    "cfg_if": re.compile(r"\bcfg_if!\s*\{"),
    "manual_cstr": re.compile(
        r"from_bytes_with_nul(?:_unchecked)?\s*\(|CString::new\s*\(\s*(?:b)?\""
    ),
    "crate_limit_attr": re.compile(
        r"#\s*!\s*\[\s*(?:recursion_limit|type_length_limit)\s*(?:\(|=)"
    ),
}
SKIP_DIRS = {".git", "target", "doc", "node_modules"}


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
        paths.extend(Path(dirpath) / f for f in filenames if f.endswith(".rs"))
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
