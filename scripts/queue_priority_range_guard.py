#!/usr/bin/env python3
"""Queue priority-range contract guard (#23208).

The live queue rejected priority 15 after a producer started emitting
it: producer and consumer disagreed on the accepted range, and the
rejection did not name the range. This guard names: a priority outside
the accepted range, producer/consumer range skew, silent clamping
(which reorders work invisibly), and rejections that do not state the
accepted range so producers cannot self-correct.
"""


def evaluate(snap):
    findings = []
    lo = snap.get("accepted_min")
    hi = snap.get("accepted_max")
    prio = snap.get("priority")
    if lo is None or hi is None:
        findings.append("accepted-range-unknown")
    elif prio is not None and not (lo <= prio <= hi):
        findings.append("priority-out-of-range")
    pmax = snap.get("producer_max")
    if pmax is not None and hi is not None and pmax > hi:
        findings.append("producer-consumer-skew")
    pmin = snap.get("producer_min")
    if pmin is not None and lo is not None and pmin < lo:
        findings.append("producer-consumer-skew")
    if snap.get("on_out_of_range") == "clamp":
        findings.append("silent-clamp")
    if snap.get("rejected") and not snap.get("rejection_names_range"):
        findings.append("rejection-unnamed-range")
    return findings


def _self_check():
    ok = {
        "accepted_min": 0,
        "accepted_max": 10,
        "priority": 5,
        "producer_min": 0,
        "producer_max": 10,
        "on_out_of_range": "reject",
    }
    assert evaluate(ok) == []
    assert "priority-out-of-range" in evaluate(dict(ok, priority=15))
    print("queue_priority_range_guard self-check OK")


if __name__ == "__main__":
    _self_check()
