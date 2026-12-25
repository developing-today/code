#!/usr/bin/env python3
"""Procedural-macro hygiene / absolute core path audit (#27212).

Tokens a proc-macro emits resolve in the caller's crate, so
standard-library references must be absolute (``::core::...`` /
``::std::...`` / ``::alloc::...``): a bare ``core::`` or ``std::``
path can be shadowed by a caller module of the same name.
Internal bindings introduced by the expansion should use
``Span::mixed_site()`` so they neither capture nor leak caller
names, and input errors must surface as spanned
``::core::compile_error!`` diagnostics, never as a panic inside
the macro (which reports only "proc-macro panicked").
"""

from __future__ import annotations

import re
import sys

_BARE_PATH = re.compile(r"(?<![\w:])(core|std|alloc)::")
_PANIC = re.compile(r"\b(panic!|unwrap\(\)|expect\()")
_PROC_MACRO = re.compile(r"#\s*\[\s*proc_macro(_derive|_attribute)?\b")
_MIXED_SITE = "Span::mixed_site()"
_CALL_SITE = "Span::call_site()"


def audit_source(path: str, text: str) -> list[str]:
    if not _PROC_MACRO.search(text):
        return []
    findings: list[str] = []
    for match in _BARE_PATH.finditer(text):
        line = text.count("\n", 0, match.start()) + 1
        findings.append(
            f"{path}:{line}: bare {match.group(1)}:: path in proc-macro "
            f"expansion; use ::{match.group(1)}:: so caller modules cannot shadow it"
        )
    if _PANIC.search(text) and "compile_error!" not in text:
        findings.append(
            f"{path}: proc-macro can panic on bad input with no "
            "::core::compile_error! path; report spanned diagnostics instead"
        )
    if _CALL_SITE in text and _MIXED_SITE not in text:
        findings.append(
            f"{path}: only Span::call_site() used; internal bindings need "
            "Span::mixed_site() to avoid capturing caller names"
        )
    return findings


def audit_workspace(sources: dict[str, str]) -> list[str]:
    findings: list[str] = []
    for path, text in sorted(sources.items()):
        findings.extend(audit_source(path, text))
    return findings


def main() -> int:
    good = (
        "#[proc_macro_derive(Foo)]\npub fn f(_: TokenStream) -> TokenStream "
        "{ quote!(::core::option::Option::None).into() }"
    )
    assert audit_source("macros/src/lib.rs", good) == []
    bad = '#[proc_macro]\npub fn f(_: TokenStream) -> TokenStream { panic!("no") }'
    assert len(audit_source("macros/src/lib.rs", bad)) == 1
    assert audit_source("app/src/main.rs", "fn main() { core::mem::drop(1); }") == []
    print("proc_macro_hygiene_audit self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
