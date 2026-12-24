#!/usr/bin/env python3
"""#[expect] lint adoption audit, RFC 2383 (#26566).

Narrow #[allow(lint)] suppressions should become
#[expect(lint, reason = "...")] so unfulfilled_lint_expectations surfaces
stale suppressions. Crate-level #![allow] and allows with a reason are
reported separately; expect without reason is flagged.
"""

import re

ATTR_RE = re.compile(r"#(!?)\[(allow|expect)\(([^)]*)\)\]")


def audit_source(source: str) -> dict:
    out = {
        "allow_narrow": [],
        "allow_crate": [],
        "expect_with_reason": [],
        "expect_without_reason": [],
        "allow_with_reason": [],
    }
    for inner, kind, args in ATTR_RE.findall(source):
        lints = [
            a.strip()
            for a in args.split(",")
            if a.strip() and not a.strip().startswith("reason")
        ]
        has_reason = "reason" in args
        if kind == "expect":
            out["expect_with_reason" if has_reason else "expect_without_reason"].extend(
                lints
            )
        elif inner == "!":
            out["allow_crate"].extend(lints)
        elif has_reason:
            out["allow_with_reason"].extend(lints)
        else:
            out["allow_narrow"].extend(lints)
    out["convertible"] = sorted(set(out["allow_narrow"]))
    out["adoption_ratio"] = len(out["expect_with_reason"]) / max(
        1, len(out["expect_with_reason"]) + len(out["allow_narrow"])
    )
    return out


def convertible_site(line: str) -> str:
    """Rewrite one narrow allow line to expect form (reason placeholder)."""
    m = ATTR_RE.search(line)
    if not m or m.group(1) == "!" or m.group(2) != "allow":
        raise ValueError("not a narrow allow attribute")
    lints = ", ".join(a.strip() for a in m.group(3).split(",") if a.strip())
    return (
        line[: m.start()]
        + f'#[expect({lints}, reason = "TODO: justify")]'
        + line[m.end() :]
    )
