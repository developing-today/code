#!/usr/bin/env python3
"""Guard for event-driven reporting delivery (#9568).

Reporting is event-driven: every report event is delivered exactly once
(dedupe key), delivery carries a receipt, undelivered events do not age
silently, quota forecasts are fresh, living report pages record their
update receipt, and dropped events are named, never silent.
"""

from __future__ import annotations

MAX_UNDELIVERED_AGE_HOURS = 1.0
MAX_FORECAST_AGE_HOURS = 6.0


def check_delivery(record: dict) -> list[str]:
    findings: list[str] = []
    seen: dict[str, str] = {}
    for event in record.get("events") or ():
        key = event.get("dedupe_key")
        if not key:
            findings.append(f"event {event.get('id')} has no dedupe key")
            continue
        if event.get("delivered"):
            if key in seen:
                findings.append(
                    f"dedupe key {key} delivered twice ({seen[key]}, {event.get('id')})"
                )
            seen[key] = event.get("id")
            if not event.get("receipt"):
                findings.append(f"delivered event {event.get('id')} has no receipt")
        elif (event.get("age_hours") or 0) > MAX_UNDELIVERED_AGE_HOURS:
            findings.append(
                f"event {event.get('id')} undelivered for {event.get('age_hours')}h "
                f"(bound {MAX_UNDELIVERED_AGE_HOURS}h)"
            )
    age = record.get("forecast_age_hours")
    if age is None or age > MAX_FORECAST_AGE_HOURS:
        findings.append("quota forecast is stale or its age is unrecorded")
    if not record.get("page_update_receipt"):
        findings.append("living report page update has no receipt")
    if (record.get("dropped_events") or 0) > 0 and not record.get(
        "dropped_events_named"
    ):
        findings.append("dropped report events must be named, never silent")
    return findings


def _good() -> dict:
    return {
        "events": [
            {"id": "e1", "dedupe_key": "k1", "delivered": True, "receipt": "r1"},
            {"id": "e2", "dedupe_key": "k2", "delivered": False, "age_hours": 0.2},
        ],
        "forecast_age_hours": 1.0,
        "page_update_receipt": "page-r1",
        "dropped_events": 0,
    }


if __name__ == "__main__":
    assert check_delivery(_good()) == []
    print("reporting_event_delivery_guard self-check OK")
