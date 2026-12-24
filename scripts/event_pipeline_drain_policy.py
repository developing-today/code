#!/usr/bin/env python3
"""Event pipeline drain policy core (#9570).

Pure core: per-kind queues drain on count OR age thresholds
(default >=10 items or oldest >=15 min), items are deduped by id,
cron triage classifies every heavy job keep/convert/retire with a
named reason, and a drain report never invents a quota forecast.
"""
from __future__ import annotations

KINDS = frozenset({"new-issue", "open-pr", "ci-failure", "mention"})
DEFAULT_COUNT = 10
DEFAULT_AGE_MIN = 15
CRON_CLASSES = frozenset({"keep-as-check", "convert-to-hook", "retire"})


class DrainError(ValueError):
    pass


def _pos_int(value, name, lo, hi):
    if not isinstance(value, int) or isinstance(value, bool) \
            or not lo <= value <= hi:
        raise DrainError(f"{name} must be an int in {lo}..{hi}")
    return value


def thresholds(kind, count=None, age_min=None):
    if kind not in KINDS:
        raise DrainError(f"unknown queue kind {kind!r}")
    return {
        "kind": kind,
        "count": _pos_int(DEFAULT_COUNT if count is None else count,
                          "count", 1, 1000),
        "age_min": _pos_int(
            DEFAULT_AGE_MIN if age_min is None else age_min,
            "age_min", 1, 1440),
    }


def dedupe_items(kind, items):
    """Items carry a stable id; duplicates from webhook + catchup
    scan collapse to one, unknown kinds and id-less items refuse."""
    if kind not in KINDS:
        raise DrainError(f"unknown queue kind {kind!r}")
    seen, out = set(), []
    for item in items:
        if not isinstance(item, dict) or not item.get("id"):
            raise DrainError("every item needs a stable id")
        if item.get("kind", kind) != kind:
            raise DrainError("item kind does not match its queue")
        if item["id"] in seen:
            continue
        seen.add(item["id"])
        out.append(item)
    return out


def drain_decision(kind, items, oldest_age_min,
                   count=None, age_min=None):
    t = thresholds(kind, count, age_min)
    unique = dedupe_items(kind, items)
    if not isinstance(oldest_age_min, (int, float)) \
            or isinstance(oldest_age_min, bool) \
            or oldest_age_min < 0:
        raise DrainError("oldest_age_min must be non-negative")
    if not unique:
        return {"drain": False, "reason": "queue empty",
                "items": 0, "kind": kind}
    if len(unique) >= t["count"]:
        return {"drain": True, "reason": "count threshold",
                "items": len(unique), "kind": kind}
    if oldest_age_min >= t["age_min"]:
        return {"drain": True, "reason": "age threshold",
                "items": len(unique), "kind": kind}
    return {"drain": False, "reason": "below both thresholds",
            "items": len(unique), "kind": kind}


def drain_plan(kind, items, oldest_age_min, quota_forecast=None,
               **kw):
    """A drain triages, ensures a queue task minds each item, and
    reports quota; a missing forecast is a named finding, never a
    fabricated number."""
    decision = drain_decision(kind, items, oldest_age_min, **kw)
    if not decision["drain"]:
        return {**decision, "actions": []}
    actions = ["triage", "ensure-queue-task", "report-quota"]
    findings = []
    if quota_forecast is None:
        findings.append("quota-forecast-missing")
    return {**decision, "actions": actions, "findings": findings,
            "quota_forecast": quota_forecast}


def classify_cron(name, classification, reason=None, hook=None):
    if not isinstance(name, str) or not name.strip():
        raise DrainError("cron needs a name")
    if classification not in CRON_CLASSES:
        raise DrainError(f"unknown cron class {classification!r}")
    if classification == "keep-as-check" and not (
            isinstance(reason, str) and reason.strip()):
        raise DrainError("a surviving cron is named with its reason")
    if classification == "convert-to-hook" and not (
            isinstance(hook, str) and hook.strip()):
        raise DrainError("convert-to-hook names the hook")
    return {"name": name, "class": classification,
            "reason": reason, "hook": hook}


def cron_triage(jobs):
    """Every heavy job classified exactly once; an unclassified or
    double-classified job is a finding, not silently kept."""
    names = [j.get("name") for j in jobs]
    dupes = sorted({n for n in names if names.count(n) > 1})
    classified = [classify_cron(j["name"], j.get("class"),
                                 j.get("reason"), j.get("hook"))
                  for j in jobs if j.get("class")]
    unclassified = sorted(j["name"] for j in jobs
                          if not j.get("class"))
    return {"classified": classified,
            "unclassified": unclassified, "duplicates": dupes,
            "complete": not unclassified and not dupes}


def _self_check():
    items = [{"id": str(i)} for i in range(10)]
    assert drain_decision("new-issue", items, 0)["drain"]
    assert drain_decision("mention", [{"id": "a"}], 15)["drain"]
    assert not drain_decision("mention", [{"id": "a"}], 14)["drain"]
    assert dedupe_items("open-pr",
                        [{"id": "1"}, {"id": "1"}]) == [{"id": "1"}]
    plan = drain_plan("ci-failure", items, 0)
    assert plan["findings"] == ["quota-forecast-missing"]
    print("event_pipeline_drain_policy self-check ok")


if __name__ == "__main__":
    _self_check()
