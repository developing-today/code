#!/usr/bin/env python3
"""OAuth 2.0 template policy: PKCE S256, exact redirects, no legacy grants (#27358).

Validates an OAuth client/server template configuration dict against
the modern baseline (RFC 6749 as narrowed by RFC 7636 PKCE and the
OAuth 2.1 draft direction):

* Authorization Code flow must require PKCE, and the only accepted
  code-challenge method is ``S256`` -- ``plain`` is rejected, as is a
  missing/optional PKCE setting.
* Implicit (``response_type=token`` / ``id_token token``) and Resource
  Owner Password Credentials grants are rejected outright.
* Redirect URIs match exactly: no wildcards, no prefix/substring
  matching, no fragment, no userinfo; ``https`` everywhere except
  loopback ``http`` for native-app development redirects.
"""

from __future__ import annotations

import sys
from urllib.parse import urlsplit

ALLOWED_GRANTS = {"authorization_code", "refresh_token", "client_credentials"}
REJECTED_GRANTS = {
    "implicit": "Implicit grant exposes tokens in the front channel; use Authorization Code + PKCE",
    "password": "Resource Owner Password grant trains users to hand over passwords; use Authorization Code + PKCE",
}
LOOPBACK_HOSTS = {"localhost", "127.0.0.1", "::1"}


def redirect_uri_problems(uri: str) -> list[str]:
    problems: list[str] = []
    if "*" in uri:
        problems.append(
            f"redirect URI {uri!r} contains a wildcard; exact matching is required"
        )
    parts = urlsplit(uri)
    if parts.fragment:
        problems.append(
            f"redirect URI {uri!r} contains a fragment, which RFC 6749 forbids"
        )
    if parts.username or parts.password:
        problems.append(f"redirect URI {uri!r} contains userinfo")
    if not parts.hostname:
        problems.append(f"redirect URI {uri!r} has no host")
    elif parts.scheme == "http" and parts.hostname not in LOOPBACK_HOSTS:
        problems.append(f"redirect URI {uri!r} uses http on a non-loopback host")
    elif parts.scheme not in ("https", "http"):
        problems.append(
            f"redirect URI {uri!r} uses scheme {parts.scheme!r}; https (or loopback http) only"
        )
    return problems


def redirect_uri_allowed(registered: list[str], presented: str) -> bool:
    """Exact string match only -- no normalisation, no prefix rules."""
    return presented in registered


def validate_config(config: dict) -> list[dict]:
    findings: list[dict] = []

    def add(rule: str, message: str) -> None:
        findings.append({"severity": "error", "rule": rule, "message": message})

    grants = set(config.get("grant_types") or [])
    for grant in sorted(grants):
        if grant in REJECTED_GRANTS:
            add(
                "rejected-grant",
                f"grant_type {grant!r} is deprecated: {REJECTED_GRANTS[grant]}",
            )
        elif grant not in ALLOWED_GRANTS:
            add(
                "unknown-grant",
                f"grant_type {grant!r} is not in the allowed set {sorted(ALLOWED_GRANTS)}",
            )

    response_types = config.get("response_types") or []
    for rt in response_types:
        tokens = set(str(rt).split())
        if "token" in tokens:
            add(
                "implicit-response-type",
                f"response_type {rt!r} returns tokens from the authorization endpoint (implicit); "
                "use response_type=code with PKCE",
            )

    if "authorization_code" in grants:
        if not config.get("pkce_required"):
            add(
                "pkce-required",
                "authorization_code grant without pkce_required=true; PKCE is mandatory for every client",
            )
        methods = config.get("code_challenge_methods") or []
        if methods != ["S256"]:
            add(
                "pkce-s256-only",
                f"code_challenge_methods must be exactly ['S256'], got {methods!r}; "
                "'plain' offers no interception protection",
            )

    for uri in config.get("redirect_uris") or []:
        for problem in redirect_uri_problems(uri):
            add("redirect-uri", problem)
    if "authorization_code" in grants and not (config.get("redirect_uris") or []):
        add(
            "redirect-uri",
            "authorization_code grant with no registered redirect_uris; "
            "exact-match registration is required",
        )

    if config.get("redirect_uri_matching", "exact") != "exact":
        add(
            "redirect-uri",
            "redirect_uri_matching must be 'exact'; prefix/wildcard matching "
            "is an open-redirector",
        )
    return findings


def _self_check() -> int:
    good = {
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "pkce_required": True,
        "code_challenge_methods": ["S256"],
        "redirect_uris": ["https://app.example.com/oauth/callback"],
    }
    assert validate_config(good) == [], validate_config(good)
    bad = dict(
        good,
        grant_types=["authorization_code", "implicit", "password"],
        code_challenge_methods=["plain"],
        redirect_uris=["https://*.example.com/cb"],
    )
    rules = {f["rule"] for f in validate_config(bad)}
    assert {"rejected-grant", "pkce-s256-only", "redirect-uri"} <= rules, rules
    assert redirect_uri_allowed(
        good["redirect_uris"], "https://app.example.com/oauth/callback"
    )
    assert not redirect_uri_allowed(
        good["redirect_uris"], "https://app.example.com/oauth/callback/extra"
    )
    print("oauth_pkce_policy self-check ok")
    return 0


def main(argv: list[str]) -> int:
    if not argv:
        return _self_check()
    print(
        "usage: oauth_pkce_policy.py  (self-check; import validate_config for templates)"
    )
    return 2


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
