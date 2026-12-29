#!/usr/bin/env python3
"""OpenTelemetry span-status / span-links instrumentation audit (#24739).

Library instrumentation must not decide that an operation succeeded: normal
spans stay Unset (the application may set Ok), an unhandled exception
recorded via RecordException is paired with Status = Error, and batch/queue
fan-in consumers link to producer spans with Span Links instead of adopting
one producer as parent (which would corrupt trace shape and sampling).

This module audits helper descriptors and scans source text for the three
violation shapes so the audit is repeatable in CI.
"""

from __future__ import annotations

import re

# Source patterns that set span status Ok from library code.
_OK_PATTERNS = (
    re.compile(r"StatusCode\.OK|Status::Ok|status_code\s*=\s*['\"]OK['\"]"),
    re.compile(r"set_status\(\s*Status\.ok|SetStatus\(codes\.Ok"),
)
_EXCEPTION_PATTERNS = (re.compile(r"record_exception|RecordException|recordException"),)
_ERROR_PATTERNS = (
    re.compile(r"StatusCode\.ERROR|Status::Error|status_code\s*=\s*['\"]ERROR['\"]"),
    re.compile(r"set_status\(\s*Status\.error|SetStatus\(codes\.Error"),
)


def audit_helper(helper: dict) -> list[str]:
    """Audit one instrumentation helper descriptor.

    Keys: name, sets_ok_on_success, records_exception, sets_error_on_exception,
    consumer_kind ("batch"|"queue"|"rpc"|None), propagation ("link"|"parent").
    """
    out = []
    name = helper.get("name", "<unnamed>")
    if helper.get("sets_ok_on_success"):
        out.append(
            f"{name}: library helper sets Status=Ok on success; "
            "normal spans must stay Unset (Ok is the application's call)"
        )
    if helper.get("records_exception") and not helper.get("sets_error_on_exception"):
        out.append(
            f"{name}: RecordException without Status=Error; "
            "an unhandled exception must pair both"
        )
    if helper.get("consumer_kind") in ("batch", "queue"):
        if helper.get("propagation") == "parent":
            out.append(
                f"{name}: {helper['consumer_kind']} fan-in consumer uses "
                "parent-child propagation; use Span Links to producers"
            )
        elif helper.get("propagation") not in ("link", None):
            out.append(f"{name}: unknown propagation {helper.get('propagation')!r}")
    return out


def scan_source(source: str, *, is_library: bool = True) -> list[str]:
    """Scan helper source text for the violation shapes."""
    out = []
    if is_library and any(p.search(source) for p in _OK_PATTERNS):
        out.append("source sets span Status=Ok from library code; leave Unset")
    if any(p.search(source) for p in _EXCEPTION_PATTERNS) and not any(
        p.search(source) for p in _ERROR_PATTERNS
    ):
        out.append("source records an exception but never sets Status=Error")
    return out


def audit_helpers(helpers: list[dict]) -> dict:
    """Audit a helper inventory; scope is recorded with the verdict."""
    findings = []
    for helper in helpers:
        findings.extend(audit_helper(helper))
    return {
        "checked": [h.get("name", "<unnamed>") for h in helpers],
        "findings": findings,
        "clean": not findings,
    }


def _self_check() -> None:
    bad = audit_helper(
        {
            "name": "queue-consumer",
            "sets_ok_on_success": True,
            "records_exception": True,
            "sets_error_on_exception": False,
            "consumer_kind": "queue",
            "propagation": "parent",
        }
    )
    assert len(bad) == 3, bad
    good = audit_helpers(
        [
            {
                "name": "rpc-client",
                "sets_ok_on_success": False,
                "records_exception": True,
                "sets_error_on_exception": True,
                "consumer_kind": "rpc",
                "propagation": "parent",
            }
        ]
    )
    assert good["clean"], good
    assert scan_source("span.record_exception(e)")
    assert not scan_source(
        "span.record_exception(e); span.set_status(StatusCode.ERROR)"
    )
    print("otel_span_status_audit self-check ok")


if __name__ == "__main__":
    _self_check()
