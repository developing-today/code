#!/usr/bin/env python3
"""Extended DNS Errors diagnostics (RFC 8914, EDNS option 15, #27131).

Surface INFO-CODE and EXTRA-TEXT in client error diagnostics (DoT/DoH
included) while keeping RCODE handling unchanged: EDE is advisory, so a
malformed or unknown EDE must never change the outcome a plain RCODE
would have produced. EXTRA-TEXT is peer-controlled, so it is sanitized
before it reaches logs or terminals.
"""
from __future__ import annotations

import sys
from dataclasses import dataclass

EDE_OPTION_CODE = 15

# RFC 8914 section 4.2 registry (subset; unknown codes stay numeric).
INFO_CODE_NAMES = {
    0: "Other Error",
    1: "Unsupported DNSKEY Algorithm",
    2: "Unsupported DS Digest Type",
    3: "Stale Answer",
    4: "Forged Answer",
    5: "DNSSEC Indeterminate",
    6: "DNSSEC Bogus",
    7: "Signature Expired",
    8: "Signature Not Yet Valid",
    9: "DNSKEY Missing",
    10: "RRSIGs Missing",
    11: "No Zone Key Bit Set",
    12: "NSEC Missing",
    13: "Cached Error",
    14: "Not Ready",
    15: "Blocked",
    16: "Censored",
    17: "Filtered",
    18: "Prohibited",
    19: "Stale NXDOMAIN Answer",
    20: "Not Authoritative",
    21: "Not Supported",
    22: "No Reachable Authority",
    23: "Network Error",
    24: "Invalid Data",
    25: "Signature Expired before Valid",
    26: "Too Early",
    27: "Unsupported NSEC3 Iterations Value",
    28: "Unable to conform to policy",
    29: "Synthesized",
}

MAX_EXTRA_TEXT_LOG = 256


@dataclass(frozen=True)
class ExtendedDnsError:
    info_code: int
    extra_text: str

    @property
    def name(self) -> str:
        return INFO_CODE_NAMES.get(self.info_code,
                                   f"Unknown EDE info-code {self.info_code}")


def parse_ede_option(data: bytes) -> ExtendedDnsError | None:
    """Parse one option-15 payload; malformed input yields None.

    Returning None (not raising) is the point: diagnostics must never
    turn a handled RCODE into a client crash.
    """
    if len(data) < 2:
        return None
    info_code = int.from_bytes(data[:2], "big")
    try:
        extra = data[2:].decode("utf-8")
    except UnicodeDecodeError:
        extra = data[2:].decode("utf-8", errors="replace")
    return ExtendedDnsError(info_code, extra)


def sanitize_extra_text(text: str, *, limit: int = MAX_EXTRA_TEXT_LOG) -> str:
    """Strip control characters (log/terminal injection) and bound length."""
    cleaned = "".join(ch if ch.isprintable() else "�" for ch in text)
    if len(cleaned) > limit:
        cleaned = cleaned[:limit] + "…"
    return cleaned


def diagnostic(rcode: int, ede: ExtendedDnsError | None) -> str:
    """One-line diagnostic; RCODE leads, EDE only annotates."""
    base = f"rcode={rcode}"
    if ede is None:
        return base
    text = sanitize_extra_text(ede.extra_text)
    suffix = f": {text}" if text else ""
    return f"{base} ede={ede.info_code} ({ede.name}){suffix}"


def outcome_unchanged(rcode: int, ede: ExtendedDnsError | None) -> int:
    """EDE never changes RCODE handling; returns the RCODE as-is."""
    return rcode


def _self_check() -> None:
    ede = parse_ede_option((6).to_bytes(2, "big") + b"bogus signature")
    assert ede is not None and ede.name == "DNSSEC Bogus"
    assert "ede=6" in diagnostic(2, ede)
    assert parse_ede_option(b"\x00") is None
    print("dns_ede self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
