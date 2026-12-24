#!/usr/bin/env python3
"""fetch_allow policy core (#21999, IDEA-0619).

Pure evaluator for [[purity.fetch_allow]] rules: exact host[:port],
schemes, methods, path prefixes, max bytes and freshness TTL, with
mandatory credential-header stripping and per-hop redirect / SSRF
validation. Manifest parsing and the actual fetch stay with the
umbrella; this core decides admissibility and nothing else.

A rule is a dict: {"host": "api.example.com", "port": 443 (opt),
"schemes": ["https"], "methods": ["GET"], "path_prefix": "/v1/",
"max_bytes": int, "ttl_seconds": int}.
"""

import ipaddress
from urllib.parse import urlsplit

CREDENTIAL_HEADERS = frozenset(
    {
        "authorization",
        "cookie",
        "proxy-authorization",
        "x-api-key",
        "x-auth-token",
        "api-key",
    }
)
MAX_BYTES_CAP = 256 * 1024 * 1024
MAX_REDIRECTS = 5
_METHODS = frozenset({"GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"})


def validate_rule(rule):
    findings = []
    host = rule.get("host", "")
    if not host or "*" in host or "/" in host or ":" in host:
        findings.append("host must be one exact hostname, no wildcard")
    port = rule.get("port")
    if port is not None and not (isinstance(port, int) and 1 <= port <= 65535):
        findings.append("port must be in 1..65535")
    schemes = rule.get("schemes") or []
    if not schemes or not set(schemes) <= {"https", "http"}:
        findings.append("schemes must be a non-empty subset of https/http")
    methods = rule.get("methods") or []
    if not methods or not set(methods) <= _METHODS:
        findings.append("methods must be non-empty known HTTP methods")
    prefix = rule.get("path_prefix", "")
    if not prefix.startswith("/") or ".." in prefix.split("/"):
        findings.append("path_prefix must be absolute, no dot segments")
    max_bytes = rule.get("max_bytes")
    if (
        not isinstance(max_bytes, int)
        or isinstance(max_bytes, bool)
        or not 1 <= max_bytes <= MAX_BYTES_CAP
    ):
        findings.append(f"max_bytes must be an int in 1..{MAX_BYTES_CAP}")
    ttl = rule.get("ttl_seconds")
    if not isinstance(ttl, int) or isinstance(ttl, bool) or ttl < 0:
        findings.append("ttl_seconds must be an int >= 0")
    return findings


def _ip_is_public(text):
    try:
        ip = ipaddress.ip_address(text)
    except ValueError:
        return None  # not an IP literal; DNS result checked by caller
    return not (
        ip.is_private
        or ip.is_loopback
        or ip.is_link_local
        or ip.is_multicast
        or ip.is_reserved
        or ip.is_unspecified
    )


def strip_credentials(headers):
    """Return headers with every credential header removed."""
    return {k: v for k, v in headers.items() if k.lower() not in CREDENTIAL_HEADERS}


def evaluate(
    rules, url, method="GET", headers=None, resolved_ips=(), content_length=None
):
    """Decide one hop. Returns (allowed, reasons, safe_headers)."""
    reasons = []
    parts = urlsplit(url)
    if parts.username or parts.password:
        reasons.append("userinfo in URL is refused")
    host = (parts.hostname or "").lower()
    public = _ip_is_public(host)
    if public is False:
        reasons.append("host is a non-public IP literal (SSRF)")
    for ip in resolved_ips:
        if _ip_is_public(ip) is not True:
            reasons.append(f"resolved address {ip} is not public (SSRF)")
    matched = None
    for rule in rules:
        if validate_rule(rule):
            continue
        if host != rule["host"].lower():
            continue
        if parts.scheme not in rule["schemes"]:
            continue
        if method not in rule["methods"]:
            continue
        port = parts.port or (443 if parts.scheme == "https" else 80)
        if rule.get("port") is not None and port != rule["port"]:
            continue
        prefix = rule["path_prefix"]
        path = parts.path or "/"
        if not (path == prefix.rstrip("/") or path.startswith(prefix)):
            continue
        matched = rule
        break
    if matched is None:
        reasons.append("no fetch_allow rule matches host/scheme/method/path")
    elif content_length is not None and content_length > matched["max_bytes"]:
        reasons.append("content_length exceeds rule max_bytes")
    safe = strip_credentials(headers or {})
    return (not reasons, reasons, safe)


def evaluate_redirect_chain(rules, urls, method="GET", headers=None):
    """Every hop is re-validated; credentials never ride a redirect."""
    if not urls:
        return False, ["empty redirect chain"], {}
    if len(urls) - 1 > MAX_REDIRECTS:
        return False, [f"more than {MAX_REDIRECTS} redirects"], {}
    safe = strip_credentials(headers or {})
    for url in urls:
        allowed, reasons, safe = evaluate(rules, url, method, safe)
        if not allowed:
            return False, reasons, safe
    return True, [], safe


def is_fresh(rule, age_seconds):
    if validate_rule(rule):
        return False
    return 0 <= age_seconds <= rule["ttl_seconds"]


def main():
    rules = [
        {
            "host": "api.example.com",
            "port": 443,
            "schemes": ["https"],
            "methods": ["GET"],
            "path_prefix": "/v1/",
            "max_bytes": 1_000_000,
            "ttl_seconds": 300,
        }
    ]
    ok, reasons, safe = evaluate(
        rules,
        "https://api.example.com/v1/items",
        "GET",
        {"Authorization": "Bearer x", "Accept": "application/json"},
        resolved_ips=["93.184.216.34"],
        content_length=42,
    )
    assert ok and reasons == [] and "Authorization" not in safe
    assert is_fresh(rules[0], 300) and not is_fresh(rules[0], 301)
    print("fetch_allow policy core OK")


if __name__ == "__main__":
    main()
