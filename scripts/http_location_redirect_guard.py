#!/usr/bin/env python3
"""Location / redirect guard (#25806, RFC 9110).

201 Created and 3xx handlers emit exactly one Location whose value
is a single URI-reference: no duplicates for a gateway to pick
between, no fragment carry-over, no scheme-relative or cross-origin
target outside the allowlist (open redirect), and no dangerous
scheme or embedded userinfo.
"""

import re
import sys
from urllib.parse import urlsplit

DANGEROUS_SCHEMES = {"javascript", "data", "vbscript", "file"}
USER_INPUT_REDIRECT_RE = re.compile(
    r"""(?:redirect|Location)[^\n]*"""
    r"""(?:request|req|params|query|form)[^\n]*"""
    r"""["'](?:next|return_url|returnTo|url|redirect|continue)["']"""
)
ALLOWLIST_RE = re.compile(r"allowlist|allow_list|allowed_origins|is_safe_url")


def check_response(status, headers, allowed_origins=(), request_origin=None):
    """Findings for one 201/3xx response. headers: [(name, value)]."""
    findings = []
    locations = [v for k, v in headers if k.lower() == "location"]
    needs_location = status == 201 or 300 <= status < 400
    if needs_location and not locations:
        return [f"location: {status} response without a Location header"]
    if len(locations) > 1:
        findings.append(
            f"location: {len(locations)} Location headers; emit "
            "exactly one so gateways cannot pick a different target"
        )
    for value in locations:
        findings.extend(_check_value(value, allowed_origins, request_origin))
    return findings


def _check_value(value, allowed_origins, request_origin):
    findings = []
    if not isinstance(value, str) or not value.strip():
        return ["location: empty Location value"]
    if value != value.strip() or any(ord(c) < 0x21 or ord(c) == 0x7F for c in value):
        findings.append(
            "location: whitespace/control characters in Location; "
            "header-splitting and parser-differential risk"
        )
    if "\\" in value:
        findings.append(
            "location: backslash in Location; browsers treat it as "
            "'/' and can be bounced cross-origin"
        )
    parts = urlsplit(value)
    if parts.fragment:
        findings.append(
            "location: fragment in redirect target; fragments carry "
            "over to the next origin and leak into client state"
        )
    if parts.scheme and parts.scheme.lower() in DANGEROUS_SCHEMES:
        findings.append(f"location: dangerous scheme {parts.scheme!r} in Location")
    if parts.username or parts.password:
        findings.append(
            "location: userinfo embedded in Location authority; "
            "credentials in URLs leak to logs and history"
        )
    if parts.netloc:
        origin = (
            f"{parts.scheme}://{parts.netloc}" if parts.scheme else f"//{parts.netloc}"
        )
        if not parts.scheme:
            findings.append(
                "location: scheme-relative Location inherits the "
                "page scheme and hides the cross-origin jump"
            )
        allowed = set(allowed_origins)
        if request_origin:
            allowed.add(request_origin)
        if origin not in allowed and parts.netloc not in allowed:
            findings.append(
                f"location: cross-origin target {origin} not in the "
                "redirect allowlist (open redirect)"
            )
    return findings


def audit_source(text):
    """Findings for one handler source text."""
    findings = []
    if not isinstance(text, str) or not text.strip():
        return ["source: empty handler, Location handling unverified"]
    if USER_INPUT_REDIRECT_RE.search(text) and not ALLOWLIST_RE.search(text):
        findings.append(
            "source: redirect target taken from request input "
            "without an allowlist / safe-url check (open redirect)"
        )
    sets = re.findall(r"""["']Location["']\s*[:=]""", text)
    if len(sets) > 1 and "append" in text.lower():
        findings.append(
            "source: Location appended more than once; set exactly one canonical value"
        )
    return findings


def _self_check():
    assert check_response(201, [("Location", "/items/42")]) == []
    assert (
        check_response(
            302,
            [("Location", "https://app.example/home")],
            request_origin="https://app.example",
        )
        == []
    )
    assert check_response(302, [("Location", "//evil.example/")])
    assert audit_source("redirect(request.args['next'])")
    print("http_location_redirect_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
