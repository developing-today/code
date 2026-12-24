#!/usr/bin/env python3
"""Guard for the reporting-architecture programme (#9568).

Category chats are insert-only and no rerouting ships before the map is
approved; hook drains fire at >=10 queued items or oldest >=15 minutes;
quota forecasts are ranges on a recorded basis and are scored; every
report page has an owning task and staleness is a defect; mobile-first is
a hard requirement; surviving crons are named with reasons.
"""

from __future__ import annotations

CATEGORIES = (
    "reports",
    "lanes",
    "designs",
    "issues_prs",
    "orchestration",
    "pools_quota",
)
FORECAST_BASES = (
    "trailing_30d",
    "since_last_reset",
    "since_config_change",
    "past_day_vs_30d",
)


def drain_due(queued: int, oldest_age_minutes: float) -> bool:
    return queued >= 10 or oldest_age_minutes >= 15


def check_plan(plan: dict) -> list[str]:
    findings: list[str] = []
    categories = set(plan.get("category_chats") or ())
    if categories != set(CATEGORIES):
        findings.append(
            f"category map must cover {sorted(CATEGORIES)}, missing {sorted(set(CATEGORIES) - categories)}"
        )
    if plan.get("jobs_read_category_chat"):
        findings.append("category chats are insert-only; jobs never read them")
    if plan.get("rerouting_shipped") and not plan.get("map_approved"):
        findings.append("no rerouting ships before Drew approves the category map")
    if plan.get("drain_threshold_items", 10) > 10:
        findings.append("hook drains must fire at >=10 queued items")
    if plan.get("drain_threshold_minutes", 15) > 15:
        findings.append("hook drains must fire when the oldest item is >=15 minutes")
    forecast = plan.get("quota_forecast") or {}
    if forecast:
        if forecast.get("basis") not in FORECAST_BASES:
            findings.append(
                f"quota forecast needs a recorded basis in {FORECAST_BASES}"
            )
        if not forecast.get("range"):
            findings.append("quota forecast must be a range, never a point estimate")
        if not forecast.get("scored"):
            findings.append(
                "quota predictions are logged and scored; methodology refined"
            )
    for page in plan.get("report_pages") or ():
        if not page.get("owner_task"):
            findings.append(f"report page {page.get('name')} has no owning task")
        if page.get("stale") and not page.get("staleness_is_defect"):
            findings.append(
                f"report page {page.get('name')} is stale; staleness is a defect"
            )
        if not page.get("mobile_first"):
            findings.append(f"report page {page.get('name')} must be mobile-first")
    for cron in plan.get("surviving_crons") or ():
        if not cron.get("reason"):
            findings.append(f"surviving cron {cron.get('name')} needs a named reason")
    return findings


def _self_check() -> None:
    assert drain_due(10, 0) and drain_due(0, 15) and not drain_due(9, 14)
    good = {"category_chats": list(CATEGORIES)}
    assert check_plan(good) == [], check_plan(good)
    print("reporting_architecture_guard self-check ok")


if __name__ == "__main__":
    _self_check()
