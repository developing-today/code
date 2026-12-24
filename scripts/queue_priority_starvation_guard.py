#!/usr/bin/env python3
"""Queue priority starvation / aging guard (#23208).

The live queue rejected priority 15 after the range change;
earlier slices guarded the range itself. This guard names the
starvation side: a queued task waiting past its bound with no
aging or escalation, aging disabled while starvation is present,
a high-priority task queued behind long-running low-priority work
with no preemption note, wait time unknown, and escalations that
never actually raised the effective priority.
"""

STARVATION_BOUND_HOURS = 24


def evaluate(snap):
    findings = []
    tasks = snap.get("queued_tasks")
    if tasks is None:
        findings.append("queued-tasks-unknown")
        tasks = []
    bound = snap.get("starvation_bound_hours") or STARVATION_BOUND_HOURS
    starved = False
    for task in tasks:
        wait = task.get("wait_hours")
        if wait is None:
            findings.append("task-wait-unknown")
        elif wait > bound and not task.get("escalated"):
            findings.append("task-starved")
            starved = True
        if task.get("escalated") and not task.get(
                "effective_priority_raised"):
            findings.append("escalation-without-raise")
    if starved and snap.get("aging_enabled") is False:
        findings.append("aging-disabled-with-starvation")
    if snap.get("high_priority_waiting") \
            and snap.get("low_priority_running") \
            and not snap.get("preemption_noted"):
        findings.append("priority-inversion-unnamed")
    return findings


def _self_check():
    ok = {"queued_tasks": [{"id": "t1", "wait_hours": 2}],
          "aging_enabled": True}
    assert evaluate(ok) == []
    starved = dict(ok, queued_tasks=[{"id": "t2", "wait_hours": 72}])
    assert "task-starved" in evaluate(starved)
    print("queue_priority_starvation_guard self-check OK")


if __name__ == "__main__":
    _self_check()
