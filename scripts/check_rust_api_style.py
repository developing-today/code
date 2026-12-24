#!/usr/bin/env python3
"""Lint explicit '_ in returned borrowed paths and dyn bounds (#27241).

Project conventions, following clippy::elided_lifetimes_in_paths:

1. Returned borrowed iterator/view paths name the elided lifetime:
   `-> Iter<'_, T>`, not `-> Iter<T>`. The `'_` documents that the
   return borrows from the receiver, which the bare path hides.
   Checked for the common std borrowed-view types when they appear as
   a return type without a lifetime argument.
2. `Box<dyn Trait>` in public function parameters state their
   object lifetime bound explicitly (`+ '_`, `+ 'a`, or `+ 'static`).
   The default 'static bound on Box<dyn Trait> parameters silently
   rejects borrowed values; writing the bound makes the choice --
   including a deliberate 'static -- visible at the signature.

Existing occurrences are ratcheted via BASELINE; the check fails only
when a count grows.
"""

from __future__ import annotations

import pathlib
import re
import sys

# Measured on main 2026-12-24 (scripts-test run 51606321534).
BASELINE = {"returned_borrowed_path": 0, "dyn_param_bound": 36}

BORROWED_VIEW_TYPES = (
    "Iter",
    "IterMut",
    "Drain",
    "Chunks",
    "ChunksMut",
    "Windows",
    "Split",
    "SplitMut",
    "RSplit",
    "Lines",
    "Keys",
    "Values",
    "ValuesMut",
    "Entry",
    "OccupiedEntry",
    "VacantEntry",
)
RETURNED_PATH_RE = re.compile(
    r"->\s*(?:[\w:]+::)?(" + "|".join(BORROWED_VIEW_TYPES) + r")\s*<(?!\s*')"
)
# Box<dyn Trait> or &dyn Trait inside a parameter list, with no + bound
# before the closing > or , or ) that ends the type.
# Only Box<dyn Trait> defaults to a 'static object bound; &dyn Trait
# defaults to the reference lifetime and needs no explicit bound.
DYN_PARAM_RE = re.compile(r"Box\s*<\s*dyn\s+[\w:]+(?:<[^>]*>)?\s*(?=[,)>]|$)")


def strip_comments_and_strings(text: str) -> str:
    text = re.sub(r"//[^\n]*", "", text)
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    text = re.sub(r'"(?:\\.|[^"\\])*"', '""', text)
    return text


def audit_text(text: str) -> dict[str, list[str]]:
    clean = strip_comments_and_strings(text)
    findings: dict[str, list[str]] = {key: [] for key in BASELINE}
    for match in RETURNED_PATH_RE.finditer(clean):
        findings["returned_borrowed_path"].append(
            f"-> {match.group(1)}<...> without '_"
        )
    # Parameter lists only: text between fn name(...) parens. A crude
    # scan for `fn name(` then the balanced paren group.
    for fn_match in re.finditer(
        r"\bpub\s+(?:async\s+)?fn\s+\w+\s*(?:<[^>]*>)?\s*\(", clean
    ):
        start = fn_match.end() - 1
        depth = 0
        i = start
        while i < len(clean):
            if clean[i] == "(":
                depth += 1
            elif clean[i] == ")":
                depth -= 1
                if depth == 0:
                    break
            i += 1
        params = clean[start + 1 : i]
        for match in DYN_PARAM_RE.finditer(params):
            findings["dyn_param_bound"].append(match.group(0).strip())
    return findings


def audit(root: pathlib.Path) -> dict[str, list[str]]:
    totals: dict[str, list[str]] = {key: [] for key in BASELINE}
    for path in sorted(root.rglob("*.rs")):
        if {".git", "target", "doc", "vendor", "tests", "spikes"} & set(path.parts):
            continue
        rel = path.relative_to(root)
        for rule, hits in audit_text(path.read_text(errors="ignore")).items():
            totals[rule].extend(f"{rel}: {hit}" for hit in hits)
    return totals


def main(argv: list[str]) -> int:
    root = pathlib.Path(argv[1]) if len(argv) > 1 else pathlib.Path(".")
    totals = audit(root)
    failed = False
    for rule, hits in sorted(totals.items()):
        print(f"{rule}: {len(hits)} (baseline {BASELINE[rule]})")
        for hit in hits[:20]:
            print(f"  {hit}")
        if len(hits) > BASELINE[rule]:
            failed = True
    print("rust-api-style:", "FAIL" if failed else "OK")
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
