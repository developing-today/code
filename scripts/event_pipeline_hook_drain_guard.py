#!/usr/bin/env python3
"""#9570 C2 event pipeline — webhook/catchup queue + threshold hook drain angle (lane NC, 2026-12-24)."""


def validate(r):
    f = []
    if r.get("source") not in ("webhook", "catchup", "cron"):
        f.append("event source must be webhook/catchup/cron")
    if not r.get("event_id"):
        f.append("missing event id (dedupe key)")
    if r.get("duplicate") and r.get("action") == "process":
        f.append("duplicate event must not reprocess")
    if r.get("queue_depth") is None or r["queue_depth"] < 0:
        f.append("queue depth must be measured")
    if r.get("queue_depth", 0) >= r.get("drain_threshold", 100) and not r.get(
        "drain_started"
    ):
        f.append("threshold crossed without hook drain")
    if (
        r.get("drain_batch") is None
        or r["drain_batch"] <= 0
        or r["drain_batch"] > r.get("drain_batch_max", 500)
    ):
        f.append("drain batch unbounded")
    if r.get("ordering") not in ("per-key", "global", "none-declared"):
        f.append("ordering guarantee undeclared")
    if r.get("ack_before_persist"):
        f.append("ack before persist loses events on crash")
    if r.get("catchup_gap") and not r.get("gap_tracked"):
        f.append("catchup gap untracked")
    if r.get("cron_triage") and not r.get("triage_record"):
        f.append("cron triage without record")
    return f


GOOD = dict(
    source="webhook",
    event_id="e-1",
    duplicate=False,
    action="process",
    queue_depth=12,
    drain_threshold=100,
    drain_started=False,
    drain_batch=50,
    drain_batch_max=500,
    ordering="per-key",
    ack_before_persist=False,
    catchup_gap=False,
    gap_tracked=True,
    cron_triage=False,
    triage_record=True,
)


def main():
    assert validate(dict(GOOD)) == [], validate(dict(GOOD))
    print("SELF-CHECK-PASS")


if __name__ == "__main__":
    main()
