#!/usr/bin/env python3
"""Audit public-API visibility hygiene (#27319).

Bounded static rules (a full rustc visibility analysis is out of scope):

1. Sealed-trait re-export: `pub use ...Sealed...` publishes the sealing
   trait, defeating the seal. The sealed supertrait must stay in a
   private module and never be re-exported.
2. Unreachable pub in a private inline module: `mod inner { pub fn f }`
   with no `pub use inner::...` in the same file makes `pub` a lie --
   the item is crate-private in effect but reads as public API, and
   rustc's private_bounds/private_interfaces lints cannot see intent.
   Use pub(crate) or re-export deliberately.
3. `pub use` of a glob from a private module (`pub use inner::*;` where
   `mod inner;` is private) silently widens the API whenever inner
   gains a pub item; name re-exports explicitly instead.

Existing occurrences are ratcheted: BASELINE records the count per rule
on main when this check landed; the check fails only when a count
grows, so new violations cannot land while old ones are burned down.
"""

from __future__ import annotations

import pathlib
import re
import sys

# Measured on main 2026-12-24 (scripts-test run 51606321534).
BASELINE = {"sealed_reexport": 0, "unreachable_pub": 35, "private_glob_reexport": 55}

SEALED_REEXPORT_RE = re.compile(r"^\s*pub\s+use\s+[^;]*\b\w*Sealed\w*\b[^;]*;", re.M)
PRIVATE_MOD_RE = re.compile(r"^\s*mod\s+(\w+)\s*;", re.M)
GLOB_REEXPORT_RE = re.compile(r"^\s*pub\s+use\s+(?:crate::)?(\w+)::\*;", re.M)
INLINE_PRIVATE_MOD_RE = re.compile(r"^\s*mod\s+(\w+)\s*\{", re.M)
PUB_ITEM_RE = re.compile(
    r"^\s*pub\s+(?:fn|struct|enum|trait|type|const|static|union)\s+(\w+)", re.M
)


def strip_comments_and_strings(text: str) -> str:
    text = re.sub(r"//[^\n]*", "", text)
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    text = re.sub(r'"(?:\\.|[^"\\])*"', '""', text)
    return text


def audit_text(text: str) -> dict[str, list[str]]:
    clean = strip_comments_and_strings(text)
    findings: dict[str, list[str]] = {
        "sealed_reexport": [],
        "unreachable_pub": [],
        "private_glob_reexport": [],
    }
    for match in SEALED_REEXPORT_RE.finditer(clean):
        findings["sealed_reexport"].append(match.group(0).strip())
    private_mods = set(PRIVATE_MOD_RE.findall(clean))
    for match in GLOB_REEXPORT_RE.finditer(clean):
        if match.group(1) in private_mods:
            findings["private_glob_reexport"].append(match.group(0).strip())
    # Inline private modules: scan the braced body at brace depth 1 for
    # pub items, unless the file re-exports from that module by name.
    for match in INLINE_PRIVATE_MOD_RE.finditer(clean):
        name = match.group(1)
        if name == "tests" or name.endswith("_serde"):
            continue  # test helpers; serde with= modules need pub fns
        if re.search(rf"pub\s+use\s+(?:crate::)?{re.escape(name)}::", clean):
            continue
        depth = 1
        i = match.end()
        body_start = i
        while i < len(clean) and depth:
            if clean[i] == "{":
                depth += 1
            elif clean[i] == "}":
                depth -= 1
            i += 1
        body = clean[body_start : i - 1]
        # Only depth-1 items: blank nested braced blocks crudely by
        # tracking depth per line.
        depth = 1
        for line in body.splitlines():
            if depth == 1:
                item = PUB_ITEM_RE.match(line)
                if item:
                    findings["unreachable_pub"].append(
                        f"mod {name}: pub {item.group(1)}"
                    )
            depth += line.count("{") - line.count("}")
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
    print("pub-api-hygiene:", "FAIL" if failed else "OK")
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
