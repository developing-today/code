#!/usr/bin/env python3
"""Telemetry-stamp completeness guard for queue events (#16904).

The turso claim/complete path recorded provider/model/variant/session
as null on every event, making adoption unmeasurable. This pure core
judges a batch of task events: claimed/completed events must carry all
four stamps as non-empty strings; a null or blank stamp is a finding,
never silently counted as adopted. The adoption share is computed
only over stamp-bearing completions.
"""

STAMP_FIELDS = ("provider", "model", "variant", "session_id")
STAMPED_KINDS = ("claimed", "completed")


def event_findings(event):
    """Findings for one event dict; empty list means fully stamped."""
    if not isinstance(event, dict):
        return ["event is not an object: %r" % (event,)]
    if event.get("kind") not in STAMPED_KINDS:
        return []
    findings = []
    for field in STAMP_FIELDS:
        value = event.get(field)
        if not isinstance(value, str) or not value.strip():
            findings.append("%s event missing %s stamp" % (event.get("kind"), field))
    return findings


def adoption_share(events):
    """(stamped_completions, total_completions, share or None).

    Share is None when there are no completions: an empty window is
    unmeasurable, not 100% adopted.
    """
    completions = [
        e for e in events if isinstance(e, dict) and e.get("kind") == "completed"
    ]
    stamped = [e for e in completions if not event_findings(e)]
    if not completions:
        return 0, 0, None
    return len(stamped), len(completions), len(stamped) / len(completions)


def audit(events):
    """All findings across a batch, prefixed with the event index."""
    out = []
    for i, event in enumerate(events):
        for finding in event_findings(event):
            out.append("event[%d]: %s" % (i, finding))
    return out


def _self_check():
    good = {
        "kind": "completed",
        "provider": "p",
        "model": "m",
        "variant": "v",
        "session_id": "s",
    }
    bad = {
        "kind": "completed",
        "provider": None,
        "model": None,
        "variant": None,
        "session_id": None,
    }
    assert event_findings(good) == []
    assert len(event_findings(bad)) == 4
    assert adoption_share([good, bad]) == (1, 2, 0.5)
    assert adoption_share([]) == (0, 0, None)
    print("queue_telemetry_stamp_guard: self-check ok")


if __name__ == "__main__":
    _self_check()
