#!/usr/bin/env python3
"""Guard against the retired sparse queue-priority allowlist (#23208).

The live claim path rejected priority 15 with "not on the design scale
[10, 20, 30, 40, 50, 70, 90]" long after the source validator moved to
integer priorities 1-999. This pure core pins the current contract so a
serving-path validator can be checked against it: any integer in
[1, 999] is claimable (expedite 15 included); booleans, floats, strings,
and out-of-range values fail closed with a named reason.
"""

MIN_PRIORITY = 1
MAX_PRIORITY = 999
RETIRED_SCALE = (10, 20, 30, 40, 50, 70, 90)


def validate_priority(value):
    """Return (ok, reason). Never raises on malformed input."""
    if isinstance(value, bool) or value is None:
        return False, "priority must be an integer, got %r" % (value,)
    if isinstance(value, float):
        if not value.is_integer():
            return False, "priority must be a whole number, got %r" % (value,)
        value = int(value)
    if not isinstance(value, int):
        return False, "priority must be an integer, got %r" % (value,)
    if value < MIN_PRIORITY or value > MAX_PRIORITY:
        return False, "priority %d outside [%d, %d]" % (
            value,
            MIN_PRIORITY,
            MAX_PRIORITY,
        )
    return True, "ok"


def audit_validator(accepts):
    """Check a serving-path predicate against the contract.

    Returns a list of findings; empty means the predicate agrees with
    the 1-999 integer scale on every probe, including off-retired-scale
    values like 15 that the old allowlist quarantined.
    """
    findings = []
    for probe in (1, 15, 25, 99, 500, 999):
        if not accepts(probe):
            findings.append(
                "in-range priority %d rejected (retired allowlist?)" % probe
            )
    for probe in (0, -1, 1000):
        if accepts(probe):
            findings.append("out-of-range priority %d accepted" % probe)
    return findings


def _self_check():
    assert validate_priority(15)[0]
    assert not validate_priority(0)[0]
    assert audit_validator(lambda p: validate_priority(p)[0]) == []
    stale = audit_validator(lambda p: p in RETIRED_SCALE)
    assert any("15" in f for f in stale), stale
    print("queue_priority_scale_guard: self-check ok")


if __name__ == "__main__":
    _self_check()
