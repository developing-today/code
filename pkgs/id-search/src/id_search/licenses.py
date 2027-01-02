"""License classification: composable SPDX-ish expressions + scoped overrides.

Expression tree: ("lic", id) | ("and", [..]) | ("or", [..]).
Sidebar render: bullets for top-level AND, commas for OR:  x AND (y OR z)
  -> "• x\n• y, z"  (each bullet must hold; comma = pick one)
Scoped rules override by path glob, most specific wins; nuance rules
(e.g. bitmaps CC-BY-SA) layer on top of the base expression.
Findings (header/function/readme/license-file) go to an outbox; a
validation pass merges them into classifications (see classify_store).
"""

from __future__ import annotations
import fnmatch, re
from dataclasses import dataclass, field


def lic(i):
    return ("lic", i)


def AND(*xs):
    flat = []
    for x in xs:
        flat += x[1] if x[0] == "and" else [x]
    seen = []
    for x in flat:
        if x not in seen:
            seen.append(x)
    return seen[0] if len(seen) == 1 else ("and", seen)


def OR(*xs):
    flat = []
    for x in xs:
        flat += x[1] if x[0] == "or" else [x]
    seen = []
    for x in flat:
        if x not in seen:
            seen.append(x)
    return seen[0] if len(seen) == 1 else ("or", seen)


def render(expr) -> str:
    if expr[0] == "lic":
        return expr[1]
    if expr[0] == "or":
        return "(" + " OR ".join(render(x) for x in expr[1]) + ")"
    return " AND ".join(render(x) for x in expr[1])


def sidebar(expr) -> str:
    parts = expr[1] if expr[0] == "and" else [expr]
    lines = []
    for p in parts:
        if p[0] == "or":
            lines.append("• " + ", ".join(render(x) for x in p[1]))
        else:
            lines.append("• " + render(p))
    return "\n".join(lines)


@dataclass
class LicenseRule:
    scope: str  # path glob, e.g. "apps/foo/**" or "**/*.png"
    expr: object
    source: str  # file that declared it, e.g. LICENSE.BOML
    kind: str = "override"  # override | nuance | declare
    note: str = ""

    def specificity(self):
        return len(self.scope.replace("*", ""))


@dataclass
class LicenseFinding:
    path: str
    expr: object
    source: str
    where: str  # header|function|readme|license-file
    confidence: float = 0.9


SPDX_HINTS = [
    (r"BlueOak-1\.0\.0|Blue Oak Model License", "BlueOak-1.0.0"),
    (r"Apache License,? Version 2\.0|Apache-2\.0", "Apache-2.0"),
    (r"MIT License|SPDX-License-Identifier:\s*MIT\b", "MIT"),
    (r"CC[- ]BY[- ]SA[- ]4\.0|Creative Commons Attribution-ShareAlike", "CC-BY-SA-4.0"),
    (r"SPDX-License-Identifier:\s*([A-Za-z0-9.+-]+)", None),
]


def detect(text: str):
    found = []
    for pat, name in SPDX_HINTS:
        m = re.search(pat, text)
        if m:
            found.append(name or m.group(1))
    return OR(*[lic(f) for f in dict.fromkeys(found)]) if found else None


def collect_findings(files: dict) -> list:
    """files: path -> text (license files, READMEs, headers)."""
    out = []
    for path, text in files.items():
        base = path.rsplit("/", 1)[-1]
        where = (
            "license-file"
            if base.upper().startswith(("LICENSE", "LICENCE", "COPYING"))
            else "readme"
            if base.upper().startswith("README")
            else "header"
        )
        expr = detect(text[:4000])
        if expr:
            out.append(LicenseFinding(path, expr, path, where))
    return out


def resolve(path: str, rules: list, root_expr=None):
    """Most specific override wins as base; nuance rules AND on top.
    Root licenses (Apache/MIT at repo root) stay unless a rule explicitly
    overrides/excludes them — BlueOak app inside Apache/MIT repo resolves
    BlueOak AND (Apache OR MIT) unless README says 'only BlueOak applies',
    which is recorded as kind=override with note and drops the root expr."""
    overrides = [
        r for r in rules if r.kind == "override" and fnmatch.fnmatch(path, r.scope)
    ]
    nuances = [
        r for r in rules if r.kind == "nuance" and fnmatch.fnmatch(path, r.scope)
    ]
    base = None
    applied = []
    if overrides:
        best = max(overrides, key=lambda r: r.specificity())
        applied.append(best)
        base = best.expr
        if root_expr and "only" not in best.note.lower():
            base = AND(base, root_expr)
    elif root_expr:
        base = root_expr
    for n in sorted(nuances, key=lambda r: r.specificity()):
        base = AND(base, n.expr) if base else n.expr
        applied.append(n)
    return base, applied


def structured(path, rules, root_expr=None):
    """Composable object for storage/sidebar, e.g.
    {expr, sidebar, overrides:[{scope,source,note}], root_inherited:bool}"""
    expr, applied = resolve(path, rules, root_expr)
    return {
        "path": path,
        "expr": render(expr) if expr else None,
        "sidebar": sidebar(expr) if expr else None,
        "applied": [
            {"scope": r.scope, "source": r.source, "kind": r.kind, "note": r.note}
            for r in applied
        ],
        "root_inherited": bool(
            root_expr and not any("only" in r.note.lower() for r in applied)
        ),
    }
