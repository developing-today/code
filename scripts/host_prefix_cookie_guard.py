#!/usr/bin/env python3
"""Guard for #23910: __Host- prefixed session/CSRF cookies.

Single-host session and CSRF cookies must use the __Host- prefix with
Path=/, Secure, no Domain attribute, HttpOnly for session cookies, and a
bounded relative Max-Age lifetime (no absolute Expires), so a sibling
subdomain cannot toss/overwrite them.
"""

import sys

MAX_MAX_AGE_SECONDS = 30 * 24 * 3600  # 30 days


def validate(record):
    findings = []
    name = record.get("name") or ""
    kind = record.get("kind")
    if kind in ("session", "csrf") and not name.startswith("__Host-"):
        findings.append(f"{kind} cookie name lacks __Host- prefix")
    if record.get("path") != "/":
        findings.append("__Host- cookie Path is not /")
    if not record.get("secure"):
        findings.append("__Host- cookie missing Secure")
    if record.get("domain"):
        findings.append("__Host- cookie carries a Domain attribute")
    if kind == "session" and not record.get("httponly"):
        findings.append("session cookie missing HttpOnly")
    max_age = record.get("max_age_seconds")
    if max_age is None:
        findings.append("cookie lifetime unbounded (no Max-Age)")
    elif max_age <= 0 or max_age > MAX_MAX_AGE_SECONDS:
        findings.append("cookie Max-Age not a bounded positive lifetime")
    if record.get("expires_present"):
        findings.append("absolute Expires used instead of relative Max-Age")
    if record.get("samesite") not in ("Lax", "Strict"):
        findings.append("SameSite not Lax or Strict")
    return findings


def _good():
    return {
        "name": "__Host-session",
        "kind": "session",
        "path": "/",
        "secure": True,
        "httponly": True,
        "domain": None,
        "max_age_seconds": 86400,
        "expires_present": False,
        "samesite": "Lax",
    }


def main():
    assert validate(_good()) == []
    bad = dict(_good(), domain="example.com")
    assert validate(bad), "Domain attribute must be flagged"
    print("host_prefix_cookie_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
