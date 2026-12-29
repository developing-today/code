#!/usr/bin/env python3
"""#[diagnostic::do_not_recommend] + #[expect] policy (#26553).

Companion to rust_expect_lint_audit.py (#26566, narrow allow->expect
conversion).  This audit covers the remaining half: blanket impls
that should carry #[diagnostic::do_not_recommend] so solver errors
do not recommend them, and the unfulfilled_lint_expectations gate
that must stay at warn/deny for #[expect] (RFC 2383) to surface
stale suppressions.  No allowance is widened by this evaluation.
Refs #21513.
"""

from __future__ import annotations

import re
import sys

IMPL_RE = re.compile(
    r"(?P<attrs>(?:#\[[^\]]*\]\s*)*)impl\s*(?:<[^>]*>)?\s*"
    r"(?P<trait>[\w:]+(?:<[^>]*>)?)\s+for\s+(?P<type>[^\{]+)\{"
)
EXPECT_RE = re.compile(r"#(!?)\[expect\(([^)]*)\)\]")
LEVEL_RE = re.compile(
    r"#(!?)\[(allow|warn|deny|forbid)\(([^)]*unfulfilled_lint_expectations[^)]*)\)\]"
)


def audit_impls(source):
    """Blanket/generic impls missing do_not_recommend are findings."""
    findings = []
    for match in IMPL_RE.finditer(source):
        attrs, trait, ty = (
            match.group("attrs"),
            match.group("trait"),
            match.group("type").strip(),
        )
        generic = "<" in ty or ty.startswith(("T", "U")) or "impl " in ty
        if generic and "do_not_recommend" not in attrs:
            findings.append(
                {
                    "code": "blanket-impl-recommended",
                    "detail": f"impl {trait} for {ty}: add #[diagnostic::do_not_recommend]",
                }
            )
        if "do_not_recommend" in attrs and not generic:
            findings.append(
                {
                    "code": "do-not-recommend-on-concrete",
                    "detail": f"impl {trait} for {ty}: concrete impls should stay recommendable",
                }
            )
    return findings


def audit_expect_policy(source):
    """#[expect] needs a reason and an unfulfilled gate that fires."""
    findings = []
    for _inner, args in EXPECT_RE.findall(source):
        if "reason" not in args:
            findings.append(
                {
                    "code": "expect-without-reason",
                    "detail": f'#[expect({args})] needs reason = "..."',
                }
            )
    for _inner, level, _args in LEVEL_RE.findall(source):
        if level == "allow":
            findings.append(
                {
                    "code": "unfulfilled-expectations-allowed",
                    "detail": "allow(unfulfilled_lint_expectations) defeats #[expect]; use warn/deny",
                }
            )
    return findings


def audit_source(source):
    return audit_impls(source) + audit_expect_policy(source)


def main(argv=None):
    sample = (
        "#[diagnostic::do_not_recommend]\n"
        "impl<T> From<T> for Wrapper<T> {}\n"
        '#[expect(dead_code, reason = "kept for FFI")]\nfn f() {}\n'
        "#![warn(unfulfilled_lint_expectations)]\n"
    )
    findings = audit_source(sample)
    print(f"rust diagnostic audit: findings={len(findings)}")
    for finding in findings:
        print(f"  {finding['code']}: {finding['detail']}")
    return 0 if not findings else 1


if __name__ == "__main__":
    sys.exit(main())
