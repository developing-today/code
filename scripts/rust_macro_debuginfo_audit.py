#!/usr/bin/env python3
"""Audit macro_rules! definitions for collapse_debuginfo hygiene (#27190).

Internal helper macros (no #[macro_export]) should carry
#[collapse_debuginfo(yes)] (or (internal)) so stepping in a debugger does
not descend into boilerplate expansions. Exported macros are reported
separately: collapsing their debuginfo is the defining crate's choice,
but downstream users may want to step in, so they are not violations.

Also evaluates #[debugger_visualizer] adoption evidence: existing
visualizer attributes and .natvis/.gdb script files in the tree.
"""

from __future__ import annotations

import os
import re
import sys

MACRO_RE = re.compile(
    r"(?P<attrs>(?:[ \t]*#\[[^\]]*\][ \t]*\n)*)"
    r"[ \t]*(?:pub(?:\([^)]*\))?[ \t]+)?macro_rules![ \t]*(?P<name>[A-Za-z_][A-Za-z0-9_]*)"
)
COLLAPSE_OK = re.compile(r"#\[collapse_debuginfo\((?:yes|internal)\)\]")
EXPORT_RE = re.compile(r"#\[macro_export(?:\([^)]*\))?\]")
VISUALIZER_RE = re.compile(r"#\[debugger_visualizer\(")
SKIP_DIRS = {".git", "target", "node_modules"}


def iter_rs_files(root):
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = [d for d in dirnames if d not in SKIP_DIRS]
        for name in sorted(filenames):
            if name.endswith(".rs"):
                yield os.path.join(dirpath, name)


def audit_text(text, path="<text>"):
    """Return list of macro records found in one source file's text."""
    records = []
    for match in MACRO_RE.finditer(text):
        attrs = match.group("attrs") or ""
        records.append(
            {
                "path": path,
                "line": text.count("\n", 0, match.start()) + 1,
                "name": match.group("name"),
                "exported": bool(EXPORT_RE.search(attrs)),
                "collapse_debuginfo": bool(COLLAPSE_OK.search(attrs)),
            }
        )
    return records


def audit(root):
    macros = []
    visualizer_attrs = 0
    visualizer_files = []
    for path in iter_rs_files(root):
        with open(path, encoding="utf-8", errors="replace") as handle:
            text = handle.read()
        macros.extend(audit_text(text, os.path.relpath(path, root)))
        count = len(VISUALIZER_RE.findall(text))
        if count:
            visualizer_attrs += count
            visualizer_files.append(os.path.relpath(path, root))
    script_files = []
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = [d for d in dirnames if d not in SKIP_DIRS]
        for name in filenames:
            if name.endswith((".natvis", ".gdb")):
                script_files.append(os.path.relpath(os.path.join(dirpath, name), root))
    internal = [m for m in macros if not m["exported"]]
    violations = [m for m in internal if not m["collapse_debuginfo"]]
    return {
        "macros": macros,
        "internal": internal,
        "exported": [m for m in macros if m["exported"]],
        "violations": violations,
        "visualizer_attrs": visualizer_attrs,
        "visualizer_files": visualizer_files,
        "visualizer_scripts": sorted(script_files),
    }


def evaluate_visualizers(report):
    """Evidence-based adopt/decline decision for #[debugger_visualizer].

    Adopt only when visualizer scripts already exist to embed; otherwise
    decline: authoring both Natvis (MSVC) and GDB Python visualizers for
    container types, with no existing scripts and no debugger-specific
    test harness in tree, is unmaintained surface. Revisit when a crate
    ships a custom container whose debug view is actively painful.
    """
    if report["visualizer_scripts"] or report["visualizer_attrs"]:
        return {
            "decision": "adopt",
            "reason": "visualizer scripts/attributes already present in tree",
        }
    return {
        "decision": "decline",
        "reason": (
            "no .natvis/.gdb scripts and no #[debugger_visualizer] "
            "attributes in tree; dual-debugger visualizers would be new "
            "unmaintained surface with no test harness"
        ),
    }


def main(argv):
    root = argv[1] if len(argv) > 1 else "."
    report = audit(root)
    decision = evaluate_visualizers(report)
    print(
        "macro_rules: total={} internal={} exported={} "
        "internal_missing_collapse_debuginfo={}".format(
            len(report["macros"]),
            len(report["internal"]),
            len(report["exported"]),
            len(report["violations"]),
        )
    )
    for violation in report["violations"]:
        print(
            "MISSING {path}:{line} macro_rules! {name}".format(**violation)
        )
    print(
        "debugger_visualizer: attrs={} scripts={} decision={} ({})".format(
            report["visualizer_attrs"],
            len(report["visualizer_scripts"]),
            decision["decision"],
            decision["reason"],
        )
    )
    return 1 if report["violations"] else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
