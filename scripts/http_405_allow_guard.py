#!/usr/bin/env python3
"""405 / Allow guard (#25796, RFC 9110 section 15.5.6).

A 405 response must carry an Allow header listing the methods the
resource actually supports (empty Allow only when the resource is
temporarily disabled), must not be confused with 404 (no such
resource) or 501 (method not implemented anywhere), and dynamic
405s must not be cached into a stale method set.
"""
import re
import sys

KNOWN_METHODS = {"GET", "HEAD", "POST", "PUT", "PATCH", "DELETE",
                 "OPTIONS", "TRACE", "CONNECT"}
STATUS_405_RE = re.compile(r"\b405\b|MethodNotAllowed|method_not_allowed")
ALLOW_RE = re.compile(r"""["']Allow["']|\ballow\s*[:=]""", re.I)


def check_response(status, allow_methods, route_methods,
                   cache_control=None, dynamic=True,
                   temporarily_disabled=False):
    """Findings for one response. allow_methods None = header absent."""
    findings = []
    if status != 405:
        return findings
    route = [m.upper() for m in route_methods]
    if allow_methods is None:
        findings.append(
            "405: no Allow header; RFC 9110 requires Allow on 405 "
            "(empty only when temporarily disabled)")
        allow = []
    else:
        allow = [m.strip() for m in allow_methods]
        if not allow and not temporarily_disabled:
            findings.append(
                "405: empty Allow but resource is not temporarily "
                "disabled; list the supported methods")
    lowered = [m for m in allow if m != m.upper()]
    if lowered:
        findings.append(f"405: Allow methods not uppercase: {lowered}")
    unknown = [m.upper() for m in allow
               if m.upper() not in KNOWN_METHODS]
    if unknown:
        findings.append(f"405: Allow lists unknown methods {unknown}")
    if len(set(m.upper() for m in allow)) != len(allow):
        findings.append("405: duplicate methods in Allow")
    allow_set = {m.upper() for m in allow}
    if allow and allow_set != set(route):
        findings.append(
            f"405: Allow {sorted(allow_set)} does not match the "
            f"route's methods {sorted(set(route))}; clients retry "
            "with a method that will also fail")
    if dynamic and (not cache_control
                    or "no-store" not in cache_control.lower()):
        findings.append(
            "405: dynamic-route 405 without Cache-Control: no-store; "
            "a cached Allow goes stale when the route changes")
    return findings


def check_status_choice(status, resource_exists, method_implemented,
                        method_allowed):
    """405 vs 404 vs 501 must not be conflated."""
    if not resource_exists:
        expected = 404
    elif not method_implemented:
        expected = 501
    elif not method_allowed:
        expected = 405
    else:
        return []
    if status != expected:
        return [f"status: answered {status}, expected {expected} "
                "(404 no resource / 501 method unimplemented / "
                "405 method not allowed on this resource)"]
    return []


def audit_source(text):
    """Findings for one handler source text."""
    findings = []
    if not isinstance(text, str) or not text.strip():
        return ["source: empty handler, 405 handling unverified"]
    if STATUS_405_RE.search(text) and not ALLOW_RE.search(text):
        findings.append(
            "source: 405 produced with no Allow header anywhere in "
            "the handler")
    return findings


def _self_check():
    assert check_response(405, ["GET", "HEAD"], ["GET", "HEAD"],
                          cache_control="no-store") == []
    assert check_response(405, None, ["GET"], cache_control="no-store")
    assert check_status_choice(405, True, True, False) == []
    assert check_status_choice(405, False, True, False)
    print("http_405_allow_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
