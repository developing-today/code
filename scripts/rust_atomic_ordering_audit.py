#!/usr/bin/env python3
"""Rust atomic Ordering code-review audit rule (#26508).

Concurrency audit for raw ``std::sync::atomic`` calls:

- Every Release / Acquire / AcqRel / SeqCst call must name its paired
  synchronization edge in a nearby comment (``paired``, ``synchronizes``,
  ``happens-before`` or ``sync edge`` within the three preceding lines or
  a trailing comment).  An ordering with no named partner is how a
  one-sided fence survives review.
- Ordering legality per operation, mirroring the runtime panics in core:
  ``store`` takes Relaxed/Release/SeqCst only; ``load`` takes
  Relaxed/Acquire/SeqCst only; a ``compare_exchange`` failure ordering
  may not be Release/AcqRel and may not be stronger than the success
  ordering.  RMWs (``swap``/``fetch_*``) accept any ordering, but a
  one-sided Acquire/Release RMW still needs its paired edge named --
  AcqRel is the spelling that claims both directions.

``validate_source`` is the strict rule for a snippet/diff.  The CLI
audits a tree as an inventory (counts only, exit 0): the existing tree
predates the comment rule, so unpaired sites are counted for ratcheting
rather than failed wholesale.  Illegal ordering combinations found in
the tree are also only counted, since a regex cannot prove the receiver
is really an atomic.

Source supplement: research-supplement-rust-atomic-ordering-21513-b239-v1
Refs #21513, #18437, #20785.
"""

from __future__ import annotations

import os
import re
import sys
from dataclasses import dataclass

ORDERINGS = ("Relaxed", "Acquire", "Release", "AcqRel", "SeqCst")
STRENGTH = {
    name: i
    for i, name in enumerate(("Relaxed", "Acquire", "Release", "AcqRel", "SeqCst"))
}
STORE_OK = frozenset({"Relaxed", "Release", "SeqCst"})
LOAD_OK = frozenset({"Relaxed", "Acquire", "SeqCst"})
FAILURE_OK = frozenset({"Relaxed", "Acquire", "SeqCst"})
NEEDS_PAIR = frozenset({"Acquire", "Release", "AcqRel", "SeqCst"})
PAIR_MARKERS = (
    "paired",
    "synchronizes",
    "synchronises",
    "happens-before",
    "sync edge",
    "synchronization edge",
)

_CALL = re.compile(r"\.(store|load|swap|fetch_\w+|compare_exchange(?:_weak)?)\s*\(")
_ORDERING = re.compile(r"Ordering::(Relaxed|Acquire|Release|AcqRel|SeqCst)")


@dataclass(frozen=True)
class Finding:
    severity: str  # "error" | "warning"
    code: str
    message: str
    line: int = 0


def _call_args(text: str, open_paren: int) -> str:
    """Return the argument text of a call, balancing parentheses."""
    depth = 0
    for i in range(open_paren, len(text)):
        ch = text[i]
        if ch == "(":
            depth += 1
        elif ch == ")":
            depth -= 1
            if depth == 0:
                return text[open_paren + 1 : i]
    return text[open_paren + 1 :]


def _has_pair_comment(lines: list[str], lineno: int) -> bool:
    window = lines[max(0, lineno - 4) : lineno]  # 3 preceding + same line
    blob = "\n".join(window).lower()
    return any(marker in blob for marker in PAIR_MARKERS)


def validate_source(text: str) -> list[Finding]:
    findings: list[Finding] = []
    lines = text.splitlines()
    for match in _CALL.finditer(text):
        op = match.group(1)
        args = _call_args(text, match.end() - 1)
        orderings = _ORDERING.findall(args)
        if not orderings:
            continue  # ordering passed via a variable; cannot judge here
        lineno = text.count("\n", 0, match.start()) + 1
        if op == "store" and orderings[0] not in STORE_OK:
            findings.append(
                Finding(
                    "error",
                    "store-ordering",
                    f"store with Ordering::{orderings[0]} panics at runtime; "
                    "store takes Relaxed/Release/SeqCst",
                    lineno,
                )
            )
        if op == "load" and orderings[0] not in LOAD_OK:
            findings.append(
                Finding(
                    "error",
                    "load-ordering",
                    f"load with Ordering::{orderings[0]} panics at runtime; "
                    "load takes Relaxed/Acquire/SeqCst",
                    lineno,
                )
            )
        if op.startswith("compare_exchange") and len(orderings) >= 2:
            success, failure = orderings[0], orderings[1]
            if failure not in FAILURE_OK:
                findings.append(
                    Finding(
                        "error",
                        "failure-ordering",
                        f"compare_exchange failure Ordering::{failure} is "
                        "illegal; failure takes Relaxed/Acquire/SeqCst",
                        lineno,
                    )
                )
            elif STRENGTH[failure] > STRENGTH[success]:
                findings.append(
                    Finding(
                        "error",
                        "failure-stronger-than-success",
                        f"compare_exchange failure Ordering::{failure} is "
                        f"stronger than success Ordering::{success}",
                        lineno,
                    )
                )
        if any(o in NEEDS_PAIR for o in orderings) and not _has_pair_comment(
            lines, lineno
        ):
            findings.append(
                Finding(
                    "warning",
                    "unpaired-ordering",
                    f"{op} with {'/'.join(orderings)} names no paired "
                    "synchronization edge in a nearby comment",
                    lineno,
                )
            )
    return findings


def errors(findings: list[Finding]) -> list[Finding]:
    return [f for f in findings if f.severity == "error"]


def audit_tree(root: str) -> dict[str, int]:
    counts = {"files": 0, "calls": 0, "unpaired": 0, "illegal": 0}
    for name in ORDERINGS:
        counts[name] = 0
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = [d for d in dirnames if d not in ("target", ".git")]
        for filename in filenames:
            if not filename.endswith(".rs"):
                continue
            path = os.path.join(dirpath, filename)
            try:
                with open(path, encoding="utf-8", errors="replace") as fh:
                    text = fh.read()
            except OSError:
                continue
            counts["files"] += 1
            for name in _ORDERING.findall(text):
                counts[name] += 1
            for finding in validate_source(text):
                if finding.code == "unpaired-ordering":
                    counts["unpaired"] += 1
                elif finding.severity == "error":
                    counts["illegal"] += 1
            counts["calls"] += len(_CALL.findall(text))
    return counts


def main(argv: list[str]) -> int:
    root = argv[1] if len(argv) > 1 else "pkgs"
    counts = audit_tree(root)
    print(
        "atomic-ordering audit: "
        + " ".join(f"{k}={v}" for k, v in sorted(counts.items()))
    )
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
