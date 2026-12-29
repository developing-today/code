#!/usr/bin/env python3
"""Audit Roc apps for private seeded-RNG copies (#26099).

Apps should deal through the shared id-rng package (`import rng.Rng`,
`Rng.step` / `Rng.park_miller_draw`) instead of carrying a private
xorshift transition. A private copy is recognised by either:

  - a definition named `xorshift`, or
  - the xorshift64 shift triple (13/7/17) applied with bitwise_xor
    on nearby lines (the transition itself, whatever it is named), or
  - a well-known LCG multiplier (1103515245, 6364136223846793005,
    214013, or their hex spellings), or
  - a splitmix64 constant (the golden-gamma increment or either
    Stafford mix multiplier, decimal or hex).

Each hit is also classified by path context (#26099 triage): hits
under a test/tests/fixtures directory, or in a test/consumer file,
are ``test`` context (a constant there is usually a test vector, not
a stepper to migrate); everything else is ``production``. Separate
production/test counts keep test vectors from inflating the
migration inventory. Path context only -- an ``expect`` block inside
a production file still counts as production.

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
LCG_CONSTANTS = re.compile(
    r"\b(?:1103515245|6364136223846793005|214013"
    r"|0[xX]41[cC]64[eE]6[dD]|0[xX]5851[fF]42[dD]4[cC]957[fF]2[dD]"
    r"|0[xX]343[fF][dD])\b"
)
SPLITMIX_CONSTANTS = re.compile(
    r"\b(?:11400714819323198485|13787848793156543929|10723151780598845931"
    r"|0[xX]9[eE]3779[bB]97[fF]4[aA]7[cC]15"
    r"|0[xX][bB][fF]58476[dD]1[cC][eE]4[eE]5[bB]9"
    r"|0[xX]94[dD]049[bB][bB]133111[eE][bB])\b"
)
SKIP_DIRS = {".git", "target", "node_modules"}
TEST_DIRS = {"test", "tests", "fixtures"}


def hit_context(relative_path):
    """Classify a hit's path as ``test`` or ``production`` context."""
    path = Path(relative_path)
    if any(part in TEST_DIRS for part in path.parts[:-1]):
        return "test"
    stem = path.stem.lower()
    if stem.startswith("test_") or stem.endswith("_test") or stem == "consumer":
        return "test"
    return "production"


def scan_text(text):
    """Return list of (category, lineno, line) private-copy hits."""
    hits = []
    lines = text.splitlines()
    for match in NAMED.finditer(text):
        lineno = text.count("\n", 0, match.start()) + 1
        hits.append(("named_xorshift", lineno, lines[lineno - 1].strip()))
    for category, pattern in (
        ("private_lcg", LCG_CONSTANTS),
        ("private_splitmix", SPLITMIX_CONSTANTS),
    ):
        for match in pattern.finditer(text):
            lineno = text.count("\n", 0, match.start()) + 1
            hits.append((category, lineno, lines[lineno - 1].strip()))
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
        relative = str(path.relative_to(root))
        for name, lineno, line in scan_text(text):
            results.append((name, relative, lineno, line, hit_context(relative)))
    return results, shared


def main(argv):
    root = argv[1] if len(argv) > 1 else "pkgs/id/apps"
    results, shared = scan_tree(root)
    counts = {
        "named_xorshift": 0,
        "xorshift_transition": 0,
        "private_lcg": 0,
        "private_splitmix": 0,
    }
    production = dict.fromkeys(counts, 0)
    test_hits = 0
    for name, path, lineno, line, context in results:
        counts[name] += 1
        if context == "production":
            production[name] += 1
        else:
            test_hits += 1
        print(f"{name} [{context}] {path}:{lineno}: {line}")
    for name in sorted(counts):
        print(f"count {name}={counts[name]}")
        print(f"count production_{name}={production[name]}")
    print(f"count production_hits={sum(production.values())}")
    print(f"count test_context_hits={test_hits}")
    print(f"count shared_rng_import={shared}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
