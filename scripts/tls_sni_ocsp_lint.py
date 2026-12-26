#!/usr/bin/env python3
"""TLS SNI literal-IP and TLS 1.3 OCSP placement lint (#25570).

RFC 6066 section 3: the SNI HostName is a DNS name -- literal IPv4 or
IPv6 addresses are forbidden there.  RFC 8446 section 4.4.2.1: in
TLS 1.3, OCSP status is carried per-CertificateEntry via the
status_request extension; the TLS 1.2-era status_request_v2 (RFC 6961)
must not be used on a TLS 1.3 endpoint.
"""

from __future__ import annotations

import ipaddress
import re

_LABEL = re.compile(r"^[A-Za-z0-9]([A-Za-z0-9-]{0,61}[A-Za-z0-9])?$")
MAX_HOSTNAME = 253
TLS13 = "TLSv1.3"


class LintError(ValueError):
    pass


def is_literal_ip(host: str) -> bool:
    candidate = host.strip()
    if candidate.startswith("[") and candidate.endswith("]"):
        candidate = candidate[1:-1]
    candidate = candidate.split("%", 1)[0]  # zone id does not save it
    try:
        ipaddress.ip_address(candidate)
    except ValueError:
        return False
    return True


def validate_sni(host: str) -> str:
    """Validate an SNI HostName; returns the normalized (lowercase,
    no trailing dot) name or raises LintError."""
    if not host or host != host.strip():
        raise LintError("SNI HostName is empty or whitespace-padded")
    if is_literal_ip(host):
        raise LintError(
            f"SNI HostName {host!r} is a literal IP address; "
            "RFC 6066 section 3 requires a DNS name"
        )
    name = host[:-1] if host.endswith(".") else host
    if len(name) > MAX_HOSTNAME:
        raise LintError(f"SNI HostName longer than {MAX_HOSTNAME} chars")
    if "_" in name:
        raise LintError("SNI HostName contains an underscore")
    labels = name.split(".")
    if any(not _LABEL.match(label) for label in labels):
        raise LintError(f"SNI HostName {host!r} has an invalid DNS label")
    if all(label.isdigit() for label in labels):
        # e.g. 999.1.1.1 -- not a valid IP, but not a DNS name either.
        raise LintError(f"SNI HostName {host!r} is all-numeric; not a DNS name")
    return name.lower()


def audit_endpoint(config: dict) -> list[str]:
    """Audit one TLS endpoint config; returns findings.

    Recognized keys: ``sni`` (str or list), ``tls_versions`` (list),
    ``extensions`` (list of extension names offered/required), and
    ``ocsp_stapling`` (bool)."""
    findings: list[str] = []
    sni_values = config.get("sni", [])
    if isinstance(sni_values, str):
        sni_values = [sni_values]
    for host in sni_values:
        try:
            validate_sni(host)
        except LintError as exc:
            findings.append(str(exc))
    versions = config.get("tls_versions", [])
    extensions = set(config.get("extensions", []))
    if TLS13 in versions and "status_request_v2" in extensions:
        findings.append(
            "status_request_v2 on a TLS 1.3 endpoint; RFC 8446 "
            "4.4.2.1 requires per-CertificateEntry status_request"
        )
    if (
        TLS13 in versions
        and config.get("ocsp_stapling")
        and "status_request" not in extensions
    ):
        findings.append(
            "OCSP stapling enabled for TLS 1.3 but status_request "
            "extension not configured for CertificateEntry carriage"
        )
    if "status_request" in extensions and "status_request_v2" in extensions:
        findings.append(
            "both status_request and status_request_v2 configured; "
            "pick one per TLS version, v2 is TLS 1.2-only"
        )
    return findings


def self_check() -> None:
    assert validate_sni("Example.COM.") == "example.com"
    for bad in (
        "192.0.2.1",
        "[2001:db8::1]",
        "2001:db8::1",
        "999.1.1.1",
        "-bad.example",
        "bad_name.example",
        "",
    ):
        try:
            validate_sni(bad)
        except LintError:
            pass
        else:
            raise AssertionError(f"SNI {bad!r} should be rejected")
    good = {
        "sni": "api.example.com",
        "tls_versions": [TLS13],
        "extensions": ["status_request"],
        "ocsp_stapling": True,
    }
    assert audit_endpoint(good) == []
    bad_cfg = dict(good, sni="192.0.2.1", extensions=["status_request_v2"])
    assert len(audit_endpoint(bad_cfg)) == 3
    print("tls_sni_ocsp_lint self-check ok")


if __name__ == "__main__":
    self_check()
