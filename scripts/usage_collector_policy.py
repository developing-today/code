#!/usr/bin/env python3
"""Usage-hub v2 collector policy (#1111): Modal + Bitwarden SM.

Pure core: Modal is a monthly console read of credits used (no
verified API meter) showing measured-at + source; Bitwarden Secrets
Manager is a weekly count-only read (secrets + projects counts;
names/values never enter the hub). Records are dated, sourced,
cadence-checked, and stale readings render as stale, never fresh.
"""

from __future__ import annotations
import math

CADENCE = {"modal": 31 * 86400, "bitwarden-sm": 7 * 86400}
FORBIDDEN = {"name", "names", "value", "values", "secret", "token"}


class CollectorError(ValueError):
    pass


def _num(x, label):
    if (
        isinstance(x, bool)
        or not isinstance(x, (int, float))
        or not math.isfinite(x)
        or x < 0
    ):
        raise CollectorError(f"{label} must be a finite non-negative number")
    return x


def modal_record(*, credits_used, credits_total, measured_at, source):
    _num(credits_used, "credits_used")
    _num(credits_total, "credits_total")
    if credits_total == 0 or credits_used > credits_total:
        raise CollectorError("credits_used must be within a positive total")
    if source != "console-read":
        raise CollectorError("Modal has no verified API meter: console-read only")
    return {
        "service": "modal",
        "credits_used": credits_used,
        "credits_total": credits_total,
        "percent_used": round(100 * credits_used / credits_total, 2),
        "measured_at": measured_at,
        "source": source,
        "cadence": "monthly",
    }


def bitwarden_record(
    *, secrets_count, projects_count, measured_at, source, plan=None, extra=None
):
    for label, v in (
        ("secrets_count", secrets_count),
        ("projects_count", projects_count),
    ):
        if isinstance(v, bool) or not isinstance(v, int) or v < 0:
            raise CollectorError(f"{label} must be a non-negative count")
    if extra and FORBIDDEN & set(extra):
        raise CollectorError("count-only: names/values never enter the hub")
    if source != "bws-count":
        raise CollectorError("Bitwarden SM read must be bws count-only")
    return {
        "service": "bitwarden-sm",
        "secrets_count": secrets_count,
        "projects_count": projects_count,
        "measured_at": measured_at,
        "source": source,
        "cadence": "weekly",
        "plan": plan,
    }


def render(record, now):
    service = record.get("service")
    if service not in CADENCE:
        raise CollectorError("unknown service")
    if not record.get("source") or record.get("measured_at") is None:
        raise CollectorError("record must be dated and sourced")
    age = now - record["measured_at"]
    if age < 0:
        raise CollectorError("measured_at is in the future")
    return {
        **record,
        "age_seconds": age,
        "freshness": "fresh" if age <= CADENCE[service] else "stale",
    }


def snapshot(records, now):
    seen = [r["service"] for r in records]
    if len(seen) != len(set(seen)):
        raise CollectorError("duplicate service in snapshot")
    return [render(r, now) for r in records]


if __name__ == "__main__":
    m = modal_record(
        credits_used=12, credits_total=30, measured_at=0, source="console-read"
    )
    b = bitwarden_record(
        secrets_count=3, projects_count=1, measured_at=0, source="bws-count"
    )
    assert snapshot([m, b], 100)[0]["percent_used"] == 40.0
    print("usage_collector_policy self-check ok")
