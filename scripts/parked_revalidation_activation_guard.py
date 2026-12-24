#!/usr/bin/env python3
"""Parked-task revalidation activation guard (#16006).

PR #13143 excluded broker-condition parks from the default pick on
the premise the revalidation sweeper releases them, but the sweeper
defaulted to observe_only, stranding satisfied parks with no release
path. This pure core pins: observe-only plus a satisfied broker
condition is a stranded finding, not a would_release note; enabled
mode releases satisfied broker parks only; person_answer parks never
auto-release; a default setup with no scheduled sweeper is broken.
"""

BROKER_CONDITIONS = {"task_terminal", "task_status", "event_seen"}


def judge_park(condition, satisfied, mode):
    if condition == "person_answer":
        return "awaiting-person", "person_answer releases only via /wake"
    if condition not in BROKER_CONDITIONS:
        return "error", "unknown park condition %r" % (condition,)
    if not satisfied:
        return "parked", ""
    if mode == "enabled":
        return "release", ""
    if mode == "observe_only":
        return "stranded", (
            "satisfied %s park excluded from pick while sweeper is "
            "observe_only: no release path" % condition
        )
    return "error", "unknown revalidator mode %r" % (mode,)


def judge_default_setup(sweeper_scheduled, mode):
    if not sweeper_scheduled:
        return "broken", "no scheduled revalidation sweeper in default setup"
    if mode != "enabled":
        return "stranded", (
            "default sweeper mode %r never releases satisfied parks" % (mode,)
        )
    return "ok", ""


def _self_check():
    assert judge_park("task_terminal", True, "observe_only")[0] == "stranded"
    assert judge_park("event_seen", True, "enabled")[0] == "release"
    assert judge_park("person_answer", True, "enabled")[0] == "awaiting-person"
    assert judge_park("task_status", False, "enabled")[0] == "parked"
    assert judge_default_setup(True, "enabled")[0] == "ok"
    print("parked_revalidation_activation_guard self-check ok")


if __name__ == "__main__":
    _self_check()
