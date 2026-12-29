#!/usr/bin/env python3
"""Lint Deref method shadowing and dyn Trait inherent collisions (#27287).

Rust method resolution does not backtrack: once autoderef picks a
candidate receiver type, a same-named inherent method on a wrapper
shadows the Deref target's method (and vice versa for dyn Trait
inherent impls), producing surprising borrow or ambiguity errors far
from the definition. Bounded static rules:

1. A type with `impl Deref`/`DerefMut` in a file whose inherent impl in
   the same file defines a method named clone/borrow/to_owned/deref/
   deref_mut -- the classic shadow set. Rename the inherent method or
   call the target explicitly.
2. `impl dyn Trait { fn ... }` inherent methods named clone/drop/
   borrow: callers through a concrete type never see them, callers
   through dyn always do; the asymmetry is the collision.
3. `something_arc.clone()` / `something_rc.clone()` instead of
   `Arc::clone(&x)` / `Rc::clone(&x)`: the qualified form documents the
   cheap refcount clone and cannot be shadowed by a Deref target's
   clone. (Name-based heuristic; ratcheted by baseline.)

Existing occurrences are ratcheted via BASELINE; the check fails only
when a count grows.
"""

from __future__ import annotations

import pathlib
import re
import sys

BASELINE = {"deref_shadow": 0, "dyn_inherent": 0, "arc_rc_clone": 0}
SHADOW_METHODS = {"clone", "borrow", "to_owned", "deref", "deref_mut"}
DYN_METHODS = {"clone", "drop", "borrow"}

DEREF_IMPL_RE = re.compile(
    r"impl(?:<[^>]*>)?\s+(?:[\w:]+::)?Deref(?:Mut)?\s+for\s+([\w:]+)"
)
INHERENT_IMPL_RE = re.compile(r"impl(?:<[^>]*>)?\s+([A-Z]\w*)\s*(?:<[^>]*>)?\s*\{")
DYN_IMPL_RE = re.compile(r"impl(?:<[^>]*>)?\s+dyn\s+([\w:]+)[^{]*\{")
FN_RE = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+(\w+)", re.M)
ARC_RC_CLONE_RE = re.compile(r"\b(\w+_(?:arc|rc)|arc|rc)\s*\.\s*clone\s*\(\s*\)")


def strip_comments_and_strings(text: str) -> str:
    text = re.sub(r"//[^\n]*", "", text)
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    text = re.sub(r'"(?:\\.|[^"\\])*"', '""', text)
    return text


def impl_bodies(clean: str, pattern: re.Pattern) -> list[tuple[str, str]]:
    """(impl target, body) pairs using brace matching from the impl brace."""
    out = []
    for match in pattern.finditer(clean):
        brace = clean.find("{", match.start())
        if brace == -1:
            continue
        depth = 0
        i = brace
        while i < len(clean):
            if clean[i] == "{":
                depth += 1
            elif clean[i] == "}":
                depth -= 1
                if depth == 0:
                    break
            i += 1
        out.append((match.group(1), clean[brace + 1 : i]))
    return out


def audit_text(text: str) -> dict[str, list[str]]:
    clean = strip_comments_and_strings(text)
    findings: dict[str, list[str]] = {key: [] for key in BASELINE}
    deref_types = {name.split("::")[-1] for name in DEREF_IMPL_RE.findall(clean)}
    for target, body in impl_bodies(clean, INHERENT_IMPL_RE):
        if target not in deref_types:
            continue
        for fn in FN_RE.findall(body):
            if fn in SHADOW_METHODS:
                findings["deref_shadow"].append(f"{target}::{fn} shadows Deref target")
    for target, body in impl_bodies(clean, DYN_IMPL_RE):
        for fn in FN_RE.findall(body):
            if fn in DYN_METHODS:
                findings["dyn_inherent"].append(f"impl dyn {target}: fn {fn}")
    for match in ARC_RC_CLONE_RE.finditer(clean):
        findings["arc_rc_clone"].append(f"{match.group(1)}.clone()")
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
    print("deref-shadowing:", "FAIL" if failed else "OK")
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
