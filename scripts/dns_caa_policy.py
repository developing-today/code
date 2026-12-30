#!/usr/bin/env python3
"""RFC 8659 DNS CAA policy evaluation — issue #25764.

Models the property tags (issue / issuewild / iodef), critical-flag
semantics, and relevant-RRset tree climbing (parent domains and CNAME
aliases) a CA must apply before issuance. Unknown critical tags fail
closed; unknown non-critical tags are ignored, per RFC 8659 section 4.
"""

from __future__ import annotations

import re
from dataclasses import dataclass

KNOWN_TAGS = {"issue", "issuewild", "iodef"}
CRITICAL_BIT = 0x80
_TAG_RE = re.compile(r"^[a-z0-9]+$")
_LABEL_RE = re.compile(r"^[a-z0-9]([a-z0-9-]*[a-z0-9])?$")


class CaaError(ValueError):
    pass


@dataclass(frozen=True)
class CaaRecord:
    flags: int
    tag: str
    value: str

    @property
    def critical(self) -> bool:
        return bool(self.flags & CRITICAL_BIT)


def _norm_name(name: str) -> str:
    name = name.strip().lower().rstrip(".")
    if not name:
        raise CaaError("empty domain name")
    for label in name.split("."):
        if not _LABEL_RE.match(label) or len(label) > 63:
            raise CaaError(f"invalid domain label {label!r}")
    if len(name) > 253:
        raise CaaError("domain name too long")
    return name


def parse_record(flags: int, tag: str, value: str) -> CaaRecord:
    if not isinstance(flags, int) or not 0 <= flags <= 255:
        raise CaaError("flags must be an octet 0-255")
    tag = tag.strip().lower()
    if not _TAG_RE.match(tag):
        raise CaaError(f"invalid property tag {tag!r}")
    value = value.strip().strip('"')
    if tag in ("issue", "issuewild"):
        _parse_issue_value(value)
    elif tag == "iodef":
        if not (value.startswith("mailto:") or value.startswith("https://")):
            raise CaaError("iodef value must be a mailto: or https: URL")
    return CaaRecord(flags, tag, value)


def _parse_issue_value(value: str) -> tuple[str | None, dict[str, str]]:
    """Return (issuer domain or None for deny-all ';', parameters)."""
    parts = [p.strip() for p in value.split(";")]
    domain = parts[0]
    params: dict[str, str] = {}
    for param in parts[1:]:
        if not param:
            continue
        if "=" not in param:
            raise CaaError(f"malformed issue parameter {param!r}")
        key, val = param.split("=", 1)
        key = key.strip().lower()
        if not _TAG_RE.match(key) or key in params:
            raise CaaError(f"invalid/duplicate issue parameter {key!r}")
        params[key] = val.strip()
    if domain == "":
        if params:
            raise CaaError("deny-all ';' must not carry parameters")
        return None, params
    return _norm_name(domain), params


def evaluate(
    records: list[CaaRecord], ca_domain: str, *, wildcard: bool = False
) -> bool:
    """True iff ca_domain may issue. Fails closed on unknown critical tags."""
    for rec in records:
        if rec.tag not in KNOWN_TAGS and rec.critical:
            raise CaaError(f"unknown critical property tag {rec.tag!r}: must refuse")
    relevant_tag = "issuewild" if wildcard else "issue"
    relevant = [r for r in records if r.tag == relevant_tag]
    if wildcard and not relevant:
        relevant = [r for r in records if r.tag == "issue"]
    if not relevant:
        return True  # no restriction published
    ca = _norm_name(ca_domain)
    for rec in relevant:
        domain, _params = _parse_issue_value(rec.value)
        if domain is not None and domain == ca:
            return True
    return False


def iodef_targets(records: list[CaaRecord]) -> list[str]:
    return [r.value for r in records if r.tag == "iodef"]


def find_relevant(
    name: str,
    zone: dict[str, list[CaaRecord]],
    cnames: dict[str, str] | None = None,
    *,
    max_hops: int = 16,
) -> tuple[str, list[CaaRecord]] | None:
    """Tree-climb: exact name, CNAME target, then parent domains to root."""
    cnames = {_norm_name(k): _norm_name(v) for k, v in (cnames or {}).items()}
    zone = {_norm_name(k): v for k, v in zone.items()}
    current = _norm_name(name)
    seen: set[str] = set()
    hops = 0
    while True:
        if current in seen:
            raise CaaError(f"CNAME loop at {current}")
        seen.add(current)
        if zone.get(current):
            return current, zone[current]
        if current in cnames:
            hops += 1
            if hops > max_hops:
                raise CaaError("too many CNAME hops")
            current = cnames[current]
            continue
        if "." not in current:
            return None
        current = current.split(".", 1)[1]


def _self_check() -> None:
    recs = [
        parse_record(0, "issue", "letsencrypt.org"),
        parse_record(0, "iodef", "mailto:security@example.com"),
    ]
    assert evaluate(recs, "letsencrypt.org")
    assert not evaluate(recs, "other-ca.example")
    print("dns_caa_policy self-check ok")


if __name__ == "__main__":
    _self_check()
