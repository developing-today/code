#!/usr/bin/env python3
"""Audit Rust interior-mutability usage (#24035).

Rules: RefCell over Copy scalars or Option slots is a Cell candidate
(panic-free); a borrow_mut guard live across a callback invocation is a
re-entrant borrow-panic risk; UnsafeCell without a nearby SAFETY note is
flagged. RefCell over heap types (String/Vec/maps) is legitimate.
"""

import re
import sys

COPY_TYPES = {
    "bool",
    "u8",
    "u16",
    "u32",
    "u64",
    "u128",
    "usize",
    "i8",
    "i16",
    "i32",
    "i64",
    "i128",
    "isize",
    "f32",
    "f64",
    "char",
}
HEAP_TYPES = {"String", "Vec", "HashMap", "BTreeMap", "HashSet", "Box", "PathBuf"}


def audit_source(text):
    findings = []
    lines = text.splitlines()
    for i, line in enumerate(lines, 1):
        for m in re.finditer(r"RefCell\s*<\s*([A-Za-z_][A-Za-z0-9_]*)", line):
            inner = m.group(1)
            if inner in COPY_TYPES or inner == "Option":
                findings.append(
                    {
                        "line": i,
                        "kind": "cell_candidate",
                        "detail": f"RefCell<{inner}> can be Cell (panic-free)",
                    }
                )
            elif inner in HEAP_TYPES:
                findings.append(
                    {
                        "line": i,
                        "kind": "keep_refcell",
                        "detail": f"RefCell<{inner}> is legitimate heap state",
                    }
                )
        if "UnsafeCell" in line:
            window = "\n".join(lines[max(0, i - 4) : i])
            if "SAFETY" not in window:
                findings.append(
                    {
                        "line": i,
                        "kind": "unsafe_cell_undocumented",
                        "detail": "UnsafeCell without nearby SAFETY note",
                    }
                )
    # borrow_mut guard held across a callback invocation in the same block.
    guard_line = None
    for i, line in enumerate(lines, 1):
        if re.search(r"let\s+(mut\s+)?\w+\s*=.*\.borrow_mut\(\)", line):
            guard_line = i
        elif guard_line is not None:
            if re.search(
                r"\b(callback|on_event|handler|listener|emit|notify)\s*\(", line
            ):
                findings.append(
                    {
                        "line": i,
                        "kind": "reentrant_borrow_risk",
                        "detail": f"callback invoked while borrow_mut guard from line {guard_line} is live",
                    }
                )
                guard_line = None
            elif "drop(" in line or line.strip() == "}":
                guard_line = None
    return findings


def verdict(findings):
    bad = [
        f
        for f in findings
        if f["kind"]
        in ("cell_candidate", "reentrant_borrow_risk", "unsafe_cell_undocumented")
    ]
    return "action" if bad else "clean"


def main():
    sample = "struct S { n: RefCell<u32>, buf: RefCell<Vec<u8>> }"
    kinds = [f["kind"] for f in audit_source(sample)]
    assert "cell_candidate" in kinds and "keep_refcell" in kinds
    assert verdict(audit_source("struct S { n: Cell<u32> }")) == "clean"
    print("rust_interior_mutability_audit: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
