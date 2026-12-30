#!/usr/bin/env python3
"""Emit babysitter-escalation:v1 records (#5065).

The validator/tally (scripts/babysitter-escalation.py) reads records;
this is the missing producer half: build one record with every
section-4 field present, stall_minutes derived from the timestamps
(never hand-typed), and render it for the three delivery channels
(cycle report fenced JSON, bound-issue agent-note, step-4 park
reason). Escalations below ladder step 2 are refused: the design
emits only for step >= 2 / stuck / waiting-on-Drew cases, which the
caller expresses by passing step >= 2.
"""

import json
from datetime import datetime

SCHEMA = "babysitter-escalation:v1"
VERDICTS = (
    "stalled",
    "waiting",
    "errored",
    "walled",
    "blocked",
    "done-unreported",
    "finished-unverified",
)
POOL_STATES = ("open", "walled", "unknown")


def _ts(value):
    if not isinstance(value, str):
        raise ValueError("timestamp must be an ISO-8601 string")
    try:
        return datetime.fromisoformat(value.replace("Z", "+00:00"))
    except ValueError:
        raise ValueError(f"not ISO-8601: {value!r}") from None


def build_record(
    *,
    session_id,
    location,
    verdict,
    first_seen_at,
    last_activity_at,
    pool,
    nudges_used_today,
    ladder_step_reached,
    action_taken,
    recommended_next,
    evidence,
    task_id=None,
    issue=None,
    pr=None,
    blocker_verbatim=None,
):
    if verdict not in VERDICTS:
        raise ValueError(f"verdict not in design vocabulary: {verdict!r}")
    if (
        not isinstance(ladder_step_reached, int)
        or isinstance(ladder_step_reached, bool)
        or not 2 <= ladder_step_reached <= 4
    ):
        raise ValueError("escalations emit only at ladder step 2..4")
    if (
        not isinstance(nudges_used_today, int)
        or isinstance(nudges_used_today, bool)
        or nudges_used_today < 0
    ):
        raise ValueError("nudges_used_today must be a non-negative int")
    if not isinstance(pool, dict) or set(pool) != {
        "provider",
        "model",
        "used_percent",
        "state",
    }:
        raise ValueError("pool must carry provider/model/used_percent/state")
    if pool["state"] not in POOL_STATES:
        raise ValueError(f"pool.state not in design vocabulary: {pool['state']!r}")
    if not isinstance(evidence, list):
        raise ValueError("evidence must be a list")
    first, last = _ts(first_seen_at), _ts(last_activity_at)
    if last < first:
        raise ValueError("last_activity_at precedes first_seen_at")
    return {
        "schema": SCHEMA,
        "session_id": session_id,
        "location": location,
        "bound": {"task_id": task_id, "issue": issue, "pr": pr},
        "verdict": verdict,
        "first_seen_at": first_seen_at,
        "last_activity_at": last_activity_at,
        "stall_minutes": int((last - first).total_seconds() // 60),
        "pool": dict(pool),
        "nudges_used_today": nudges_used_today,
        "ladder_step_reached": ladder_step_reached,
        "action_taken": action_taken,
        "blocker_verbatim": blocker_verbatim,
        "recommended_next": recommended_next,
        "evidence": list(evidence),
    }


def render_report(record):
    return "```json\n" + json.dumps(record, indent=2, sort_keys=True) + "\n```"


def render_agent_note(record):
    bound = record["bound"]
    ref = bound.get("issue") or bound.get("task_id") or "unbound"
    return f"<!-- agent-note:v1 state=escalated ref={ref} -->\n\n" + render_report(
        record
    )


def render_park_reason(record):
    if record["ladder_step_reached"] < 4:
        raise ValueError("park reason channel applies only at ladder step 4")
    return json.dumps(record, sort_keys=True)
