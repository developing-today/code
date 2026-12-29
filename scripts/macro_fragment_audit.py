#!/usr/bin/env python3
"""Cross-edition macro_rules! fragment-specifier audit (#27415).

Scans declarative-macro matcher text for `pat` / `pat_param` (edition 2021)
and `expr` / `expr_2021` (edition 2024) metavariables and checks:

* edition availability -- `pat_param` needs edition >= 2021, `expr_2021`
  needs edition >= 2024; using either in an older-edition crate is a hard
  error at macro definition time.
* follow-set compatibility -- the token following the metavariable in the
  matcher must be in the specifier's follow set, otherwise the macro is
  rejected (or, worse, parses differently for mixed-edition callers).
* cross-edition ambiguity -- `$p:pat | ...` means different things to
  pre-2021 callers (top-level alternation not part of the fragment) and
  2021+ callers (alternation included); such matchers should use
  `pat_param` when the alternation is meant as matcher syntax, or be
  documented as 2021+-only.

This is a lexical audit, not a rustc replacement: it finds candidate
sites and names the rule each one breaks.
"""

from __future__ import annotations

import re
import sys

# Follow sets from the Rust Reference (macros by example, fragment
# specifiers). Only the specifiers this audit governs are listed in full;
# the rest are present so unknown-specifier detection stays honest.
FOLLOW_SETS = {
    "pat": {"=>", ",", "=", "|", "if", "in"},
    "pat_param": {"=>", ",", "=", "|", "if", "in"},
    "expr": {"=>", ",", ";"},
    "expr_2021": {"=>", ",", ";"},
    "ty": {",", "=>", "=", ";", ":", ">", ">>", "[", "{", "where"},
    "ident": set(),  # any token may follow
    "literal": set(),
    "tt": set(),
    "block": set(),
    "item": set(),
    "meta": set(),
    "path": {"=>", ",", "=", ";", ":", ">", ">>", "[", "{", "where", "as"},
    "stmt": {"=>", ",", ";"},
    "vis": {
        ",",
        "type",
        "ident",
        "macro",
        "const",
        "fn",
        "struct",
        "enum",
        "trait",
        "impl",
        "mod",
        "static",
        "union",
        "use",
        "extern",
        "async",
        "unsafe",
        "pub",
        "crate",
        "default",
        "auto",
        "abstract",
        "final",
        "override",
        "priv",
        "typeof",
        "unsized",
        "virtual",
        "yield",
        "try",
        "dyn",
        "move",
        "mut",
        "ref",
        "self",
        "super",
        "where",
        "while",
        "for",
        "loop",
        "match",
        "if",
        "else",
        "in",
        "return",
        "break",
        "continue",
        "let",
        "true",
        "false",
    },
    "lifetime": {",", ":", "=", ">", ">>", "[", "{", "where", "+"},
}

MIN_EDITION = {
    "pat_param": 2021,
    "expr_2021": 2024,
}

_METAVAR = re.compile(r"\$\s*([A-Za-z_][A-Za-z0-9_]*)\s*:\s*([A-Za-z_][A-Za-z0-9_]*)")
_TOKEN = re.compile(r"\s*(?:(where|if|in|as)(?![A-Za-z0-9_])|(=>|>>|[^\sA-Za-z0-9_]))")


def _following_token(source: str, end: int) -> str | None:
    """First significant token after offset ``end`` (None at end / closer)."""
    rest = source[end:]
    stripped = rest.lstrip()
    if not stripped or stripped[0] in ")]}":
        return None
    m = _TOKEN.match(rest)
    if not m:
        return None
    return m.group(1) or m.group(2)


def audit_source(source: str, edition: int = 2021) -> list[dict]:
    """Return findings for every governed metavariable in ``source``."""
    findings: list[dict] = []
    for m in _METAVAR.finditer(source):
        name, spec = m.group(1), m.group(2)
        if spec not in FOLLOW_SETS:
            findings.append(
                {
                    "metavar": name,
                    "specifier": spec,
                    "severity": "error",
                    "rule": "unknown-specifier",
                    "message": f"${name}:{spec} is not a known fragment specifier",
                }
            )
            continue
        min_ed = MIN_EDITION.get(spec)
        if min_ed is not None and edition < min_ed:
            findings.append(
                {
                    "metavar": name,
                    "specifier": spec,
                    "severity": "error",
                    "rule": "edition-availability",
                    "message": (
                        f"${name}:{spec} requires edition {min_ed} or later; "
                        f"this crate is edition {edition}"
                    ),
                }
            )
        follow = _following_token(source, m.end())
        allowed = FOLLOW_SETS[spec]
        if follow is not None and allowed and follow not in allowed:
            findings.append(
                {
                    "metavar": name,
                    "specifier": spec,
                    "severity": "error",
                    "rule": "follow-set",
                    "message": (
                        f"${name}:{spec} may not be followed by {follow!r}; "
                        f"follow set is {sorted(allowed)}"
                    ),
                }
            )
        if spec == "pat" and follow == "|":
            findings.append(
                {
                    "metavar": name,
                    "specifier": spec,
                    "severity": "warning",
                    "rule": "pat-top-alternation",
                    "message": (
                        f"${name}:pat followed by '|' is edition-sensitive: "
                        "pre-2021 callers treat '|' as matcher syntax, 2021+ "
                        "callers include the alternation in the fragment; "
                        "use pat_param if '|' is matcher syntax"
                    ),
                }
            )
        if spec == "expr" and edition >= 2024:
            findings.append(
                {
                    "metavar": name,
                    "specifier": spec,
                    "severity": "warning",
                    "rule": "expr-let-exclusion",
                    "message": (
                        f"${name}:expr in edition {edition} no longer matches "
                        "let-expressions in statement position; use expr_2021 "
                        "if mixed-edition callers pass let-expressions"
                    ),
                }
            )
    return findings


def _self_check() -> int:
    bad = audit_source("macro_rules! m { ($p:pat | $q:pat) => {} }", edition=2021)
    assert any(f["rule"] == "pat-top-alternation" for f in bad), bad
    old = audit_source("macro_rules! m { ($p:pat_param) => {} }", edition=2018)
    assert any(f["rule"] == "edition-availability" for f in old), old
    ok = audit_source("macro_rules! m { ($e:expr, $p:pat_param) => {} }", edition=2021)
    assert ok == [], ok
    print("macro_fragment_audit self-check ok")
    return 0


def main(argv: list[str]) -> int:
    if not argv:
        return _self_check()
    edition = 2021
    paths = []
    for arg in argv:
        if arg.startswith("--edition="):
            edition = int(arg.split("=", 1)[1])
        else:
            paths.append(arg)
    status = 0
    for path in paths:
        with open(path, encoding="utf-8") as fh:
            for f in audit_source(fh.read(), edition=edition):
                print(f"{path}: {f['severity']}: {f['rule']}: {f['message']}")
                if f["severity"] == "error":
                    status = 1
    return status


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
