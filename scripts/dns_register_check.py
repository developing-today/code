#!/usr/bin/env python3
"""Domain-register renewal/cost checks (developing-today/code#902 slice).

Pure core for the recurring DNS/domain register machinery: given register
records (domain, registrar, renewal date, auto-renew, price, usage/plan),
classify renewal urgency, flag records that need a human decision, order
upcoming renewals, and total the annual cost. The recurring backup job and
dashboard view remain on #902; this module is the decision logic they share.
"""

from __future__ import annotations

from dataclasses import dataclass
from datetime import date

CRITICAL_DAYS = 30
SOON_DAYS = 90

USAGE_STATES = ("in-use", "unused", "earmarked")


@dataclass(frozen=True)
class DomainRecord:
    domain: str
    registrar: str
    renewal_date: date
    auto_renew: bool
    renewal_price_usd: float | None
    usage: str  # one of USAGE_STATES
    plan: str = ""


def renewal_urgency(record: DomainRecord, today: date) -> str:
    """expired | critical (<=30d) | soon (<=90d) | ok."""
    days = (record.renewal_date - today).days
    if days < 0:
        return "expired"
    if days <= CRITICAL_DAYS:
        return "critical"
    if days <= SOON_DAYS:
        return "soon"
    return "ok"


def record_findings(record: DomainRecord, today: date) -> list[str]:
    """Human-decision flags for one record; empty means nothing to decide."""
    findings: list[str] = []
    if record.usage not in USAGE_STATES:
        findings.append(f"unknown usage state: {record.usage!r}")
    urgency = renewal_urgency(record, today)
    if urgency == "expired":
        findings.append("renewal date has passed")
    if urgency in ("expired", "critical") and not record.auto_renew:
        findings.append("renews within 30 days with auto-renew off")
    if record.usage == "unused" and not record.plan.strip():
        findings.append("unused with no plan: keep, earmark, or let lapse")
    if record.usage == "earmarked" and not record.plan.strip():
        findings.append("earmarked but no project named in plan")
    if record.renewal_price_usd is None:
        findings.append("renewal price unknown: cost tracking incomplete")
    elif record.renewal_price_usd < 0:
        findings.append("renewal price is negative")
    return findings


def register_findings(records: list[DomainRecord], today: date) -> dict[str, list[str]]:
    """Per-domain findings plus register-level duplicates, keyed by domain."""
    out: dict[str, list[str]] = {}
    seen: set[str] = set()
    for record in records:
        key = record.domain.lower()
        findings = record_findings(record, today)
        if key in seen:
            findings.append("duplicate register entry")
        seen.add(key)
        if findings:
            out.setdefault(record.domain, []).extend(findings)
    return out


def next_renewals(
    records: list[DomainRecord], today: date, limit: int = 10
) -> list[DomainRecord]:
    """Soonest renewals first; already-expired records lead the list."""
    return sorted(records, key=lambda r: (r.renewal_date, r.domain))[:limit]


def annual_cost_usd(records: list[DomainRecord]) -> float:
    """Sum of known renewal prices; unknown prices are excluded, not zeroed
    silently -- callers check record_findings for the gap."""
    return round(sum(r.renewal_price_usd or 0.0 for r in records), 2)
