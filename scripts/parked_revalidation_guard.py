#!/usr/bin/env python3
"""Parked-task revalidation activation guard (#16006).

The default pick excludes parks with broker ready-conditions
(task_terminal/task_status/event_seen) because the revalidation
sweeper owns their release -- but the sweeper ships observe-only
unless a mode file enables it, so satisfied parks strand forever.
This pure core pins the contract: observe-only plus a satisfied
broker condition is a stranded finding, never a silent would_release;
person_answer parks are never auto-released (the person's /wake owns
them); enabled mode releases satisfied broker parks and only those.
"""

BROKER_CONDITIONS = ("task_terminal", "task_status", "event_seen")
PERSON_CONDITION = "person_answer"


def judge(mode, condition, satisfied):
    """Judge one parked task under the sweeper mode.

    Returns (outcome, finding): outcome is "release", "parked",
    "stranded", or "awaiting-person".
    """
    if condition == PERSON_CONDITION:
        return "awaiting-person", ""
    if condition not in BROKER_CONDITIONS:
        return "parked", "unknown ready condition %r" % (condition,)
    if not satisfied:
        return "parked", ""
    if mode == "enabled":
        return "release", ""
    return "stranded", (
        "%s park satisfied but revalidator mode is %r; the default "
        "pick excludes it and observe-only never releases it"
        % (condition, mode))


def sweep_verdict(mode, parks):
    """A sweep is healthy only if no satisfied broker park strands."""
    stranded = [p for p in parks
                if judge(mode, p.get("condition"),
                         bool(p.get("satisfied")))[0] == "stranded"]
    if stranded:
        return "stranded:%d" % len(stranded)
    return "ok"


def _self_check():
    assert judge("observe_only", "task_terminal", True)[0] == "stranded"
    assert judge("enabled", "task_terminal", True)[0] == "release"
    assert judge("enabled", "event_seen", False)[0] == "parked"
    assert judge("enabled", "person_answer", True)[0] == "awaiting-person"
    assert sweep_verdict("observe_only",
                         [{"condition": "task_status",
                           "satisfied": True}]) == "stranded:1"
    print("parked_revalidation_guard self-check ok")


if __name__ == "__main__":
    _self_check()
