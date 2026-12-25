#!/usr/bin/env python3
"""Console-scraped quota resilience core (#10630).

Pure, host-independent policy for CDP-scraped quota pools (Mistral
first): failure classification that distinguishes a dead CDP
endpoint, a wedged browser, an expired session / login page, and a
reachable page whose data fetch fails; a staleness detector whose
detection ends in exactly one deduped repair task and re-escalates
instead of deduping into silence; and a wedge-probe verdict
(endpoint answers AND target page responsive, not just port
listening). Session expiry is a named attention state, never a
retry loop, and recovery never scripts credential handling.
"""

from __future__ import annotations

CLASSES = {"ok", "cdp-down", "browser-wedged", "session-expired", "data-fetch-failing"}


class ScrapeGuardError(ValueError):
    pass


def classify(probe):
    """probe keys: endpoint_ok, page_responsive, login_page,
    fetch_ok (booleans; missing reads as False, fail-closed)."""
    if not isinstance(probe, dict):
        raise ScrapeGuardError("probe must be an object")
    if not probe.get("endpoint_ok"):
        return "cdp-down"
    if not probe.get("page_responsive"):
        return "browser-wedged"
    if probe.get("login_page"):
        return "session-expired"
    if not probe.get("fetch_ok"):
        return "data-fetch-failing"
    return "ok"


def wedge_verdict(probe, fresh_read_landed=None):
    """Decide the CDP liveness response. A wedged browser restarts
    and must prove a fresh read; no fresh read escalates."""
    cls = classify(probe)
    if cls == "ok":
        return {"action": "none", "class": cls}
    if cls == "session-expired":
        return {
            "action": "attention",
            "class": cls,
            "reason": "sign-in needed; not a retry loop",
        }
    if cls == "browser-wedged":
        if fresh_read_landed is None:
            return {"action": "restart-and-verify", "class": cls}
        if fresh_read_landed:
            return {"action": "recovered", "class": cls}
        return {
            "action": "escalate",
            "class": cls,
            "reason": "restart produced no fresh read",
        }
    return {"action": "repair", "class": cls}


def staleness(
    pool, failure_class, last_good_age_s, threshold_s, prior_escalation=False
):
    """Detection must end in a repair action, not a note. Exactly
    one repair task per (pool, class); still stale at the next
    threshold re-escalates; a fresh read auto-closes."""
    if not isinstance(pool, str) or not pool:
        raise ScrapeGuardError("pool name required")
    if failure_class not in CLASSES:
        raise ScrapeGuardError(f"unknown failure class {failure_class!r}")
    for name, value in (
        ("last_good_age_s", last_good_age_s),
        ("threshold_s", threshold_s),
    ):
        if (
            not isinstance(value, (int, float))
            or isinstance(value, bool)
            or value != value
            or value in (float("inf"),)
        ):
            raise ScrapeGuardError(f"{name} must be a finite number")
    if threshold_s <= 0:
        raise ScrapeGuardError("threshold must be positive")
    if last_good_age_s < 0:
        raise ScrapeGuardError("age cannot be negative")
    if failure_class == "ok" or last_good_age_s < threshold_s:
        if prior_escalation and failure_class == "ok":
            return {"action": "auto-close", "pool": pool}
        return {"action": "none", "pool": pool}
    if failure_class == "session-expired":
        return {
            "action": "attention",
            "pool": pool,
            "class": failure_class,
            "reason": "sign-in needed; not a retry loop",
        }
    dedupe = f"quota-scrape-repair:{pool}:{failure_class}"
    if prior_escalation and last_good_age_s >= 2 * threshold_s:
        return {
            "action": "re-escalate",
            "pool": pool,
            "class": failure_class,
            "dedupe_key": dedupe,
        }
    if prior_escalation:
        return {
            "action": "hold",
            "pool": pool,
            "class": failure_class,
            "dedupe_key": dedupe,
        }
    return {
        "action": "create-repair",
        "pool": pool,
        "class": failure_class,
        "dedupe_key": dedupe,
    }


def _self_check():
    assert (
        classify({"endpoint_ok": True, "page_responsive": True, "fetch_ok": True})
        == "ok"
    )
    assert classify({}) == "cdp-down"
    assert (
        staleness("mistral", "browser-wedged", 7200, 3600)["action"] == "create-repair"
    )
    print("quota_scrape_guard self-check ok")


if __name__ == "__main__":
    _self_check()
