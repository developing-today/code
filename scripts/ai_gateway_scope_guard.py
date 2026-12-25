#!/usr/bin/env python3
"""Guard for developing-today/code#8821: AI Gateway "opencode-gateway" scope.

Shipped tracking home. The gateway is NOT a general inference path for
the fleet; its one narrow exception is the grounded search plane
(register C5, code#8807). It stays open until Drew parks or abandons
it, or a successor design supersedes it.
"""

ALLOWED_USES = ("grounded-search",)
TERMINAL_STATES = ("parked", "abandoned", "superseded")


def evaluate(plan):
    findings = []
    uses = plan.get("uses") or []
    for use in uses:
        if use not in ALLOWED_USES:
            findings.append(
                "gateway use %r is out of scope: not a general inference path; "
                "sole exception is the grounded search plane" % use
            )
    if plan.get("token_scope") != "inference-scoped":
        findings.append("gateway access uses the inference-scoped token only")
    if not plan.get("living_doc"):
        findings.append("gateway needs its living document linked")
    if not plan.get("register_entry"):
        findings.append("gateway needs its design-register entry (C4)")
    state = plan.get("state")
    if state not in ("open-tracking",) + TERMINAL_STATES:
        findings.append("unknown tracking state %r" % (state,))
    if state in TERMINAL_STATES and not plan.get("terminal_decision_recorded"):
        findings.append(
            "closing the tracking home needs a recorded park/abandon/supersede decision"
        )
    if plan.get("follow_on_unfiled"):
        findings.append("follow-on work must be filed as its own linked issue")
    return findings


GOOD_PLAN = {
    "uses": ["grounded-search"],
    "token_scope": "inference-scoped",
    "living_doc": "doc/living/ai-gateway-opencode-gateway.md",
    "register_entry": "C4",
    "state": "open-tracking",
    "terminal_decision_recorded": False,
    "follow_on_unfiled": False,
}


def main():
    findings = evaluate(GOOD_PLAN)
    assert not findings, findings
    print("ai_gateway_scope_guard self-check PASS")


if __name__ == "__main__":
    main()
