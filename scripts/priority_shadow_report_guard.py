#!/usr/bin/env python3
"""Read-only priority shadow report guard (#9485, PRI-07).

The shadow report validates a proposed priority model against
existing queue values without reinterpreting them silently and
without authorizing cutover: it must not mutate queue state,
divergences are named per item, missing values stay missing
(never defaulted into a band), and cutover needs a separately
scoped approval after divergences are reviewed.
"""


def judge_shadow(existing, proposed, mutated=False):
    """existing/proposed: dict id -> band or None. Returns
    (outcome, findings list)."""
    findings = []
    if mutated:
        findings.append("shadow report mutated queue state; "
                        "it is read-only by construction")
    for key in sorted(set(existing) | set(proposed)):
        old, new = existing.get(key), proposed.get(key)
        if old is None and new is not None:
            findings.append("%s: missing existing value silently "
                            "reinterpreted as %r" % (key, new))
        elif old is not None and new is None:
            findings.append("%s: existing %r dropped by proposal"
                            % (key, old))
        elif old != new:
            findings.append("%s: divergence %r -> %r" % (key, old, new))
    if mutated:
        return "mutating", findings
    if findings:
        return "divergent", findings
    return "agree", findings


def cutover_gate(separately_approved, divergences_reviewed):
    """A shadow report never authorizes its own cutover."""
    if not separately_approved:
        return "blocked", "cutover needs a separately scoped approval"
    if not divergences_reviewed:
        return "blocked", "divergences must be reviewed before cutover"
    return "ok", ""


def _self_check():
    assert judge_shadow({"a": "high"}, {"a": "high"})[0] == "agree"
    assert judge_shadow({"a": "high"}, {"a": "low"})[0] == "divergent"
    assert judge_shadow({"a": None}, {"a": "low"})[0] == "divergent"
    assert judge_shadow({}, {}, mutated=True)[0] == "mutating"
    assert cutover_gate(False, True)[0] == "blocked"
    assert cutover_gate(True, True)[0] == "ok"
    print("priority_shadow_report_guard self-check ok")


if __name__ == "__main__":
    _self_check()
