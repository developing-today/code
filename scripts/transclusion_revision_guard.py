#!/usr/bin/env python3
"""Guard for developing-today/code#22936: transclusion revision semantics.

Graph edges distinguish immutable revision-pinned transclusions (for
auditable citations) from floating live transclusions (for reusable
workspace blocks), keyed by stable entity IDs. The mode is explicit
edge metadata, never inferred from context.
"""

MODES = ("pinned", "floating")


def evaluate(plan):
    findings = []
    if not plan.get("mode_explicit_on_edge"):
        findings.append("transclusion mode must be explicit edge metadata")
    if plan.get("mode_inferred_from_context"):
        findings.append("transclusion mode must not be inferred from context")
    modes = plan.get("supported_modes") or []
    if tuple(modes) != MODES:
        findings.append("supported modes must be exactly %r, got %r" % (MODES, modes))
    if not plan.get("pinned_carries_immutable_revision"):
        findings.append("pinned transclusion must carry an immutable revision")
    if plan.get("pinned_target_can_move"):
        findings.append("pinned transclusion target must not move")
    if not plan.get("floating_keyed_by_stable_entity_id"):
        findings.append("floating transclusion must key by stable entity ID")
    if not plan.get("citation_requires_pinned"):
        findings.append("auditable citations require pinned transclusions")
    if plan.get("mode_switch_silent"):
        findings.append("switching pinned/floating must not be silent")
    return findings


GOOD_PLAN = {
    "mode_explicit_on_edge": True,
    "mode_inferred_from_context": False,
    "supported_modes": ["pinned", "floating"],
    "pinned_carries_immutable_revision": True,
    "pinned_target_can_move": False,
    "floating_keyed_by_stable_entity_id": True,
    "citation_requires_pinned": True,
    "mode_switch_silent": False,
}


def main():
    findings = evaluate(GOOD_PLAN)
    assert not findings, findings
    print("transclusion_revision_guard self-check PASS")


if __name__ == "__main__":
    main()
