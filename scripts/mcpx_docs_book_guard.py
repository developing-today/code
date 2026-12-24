#!/usr/bin/env python3
"""Guard for developing-today/code#1888: mcpx docs book structure.

The book is one site with three levels of detail (not book sections), a
machine-readable twin of every page for agents, and reference pages
generated from the code so they cannot drift. This guard checks a plan
dict describing the book against those invariants.
"""

LEVELS = ("overview", "manual", "compendium")


def evaluate(plan):
    findings = []
    levels = plan.get("levels") or []
    if tuple(levels) != LEVELS:
        findings.append(
            "levels must be exactly overview/manual/compendium, got %r" % (levels,)
        )
    if plan.get("levels_are_sections"):
        findings.append("levels are levels of detail, not book sections")
    if not plan.get("agent_twin_every_page"):
        findings.append("every page needs a machine-readable twin for agents")
    if not plan.get("reference_generated_from_code"):
        findings.append("reference pages must be generated from code, not hand-written")
    if plan.get("hand_edited_reference"):
        findings.append("hand-edited reference pages drift; generate them instead")
    path = plan.get("level1_path") or []
    if list(path) != ["home", "overview", "quick-start"]:
        findings.append("level 1 path must be home -> overview -> quick-start")
    if not plan.get("ci_checks_owned_by_testing_trackers"):
        findings.append(
            "docs CI checks are owned by the testing trackers, not the book"
        )
    if not plan.get("platform_tracker_linked"):
        findings.append("book plan must link the site-platform tracker it stands on")
    return findings


GOOD_PLAN = {
    "levels": ["overview", "manual", "compendium"],
    "levels_are_sections": False,
    "agent_twin_every_page": True,
    "reference_generated_from_code": True,
    "hand_edited_reference": False,
    "level1_path": ["home", "overview", "quick-start"],
    "ci_checks_owned_by_testing_trackers": True,
    "platform_tracker_linked": True,
}


def main():
    findings = evaluate(GOOD_PLAN)
    assert not findings, findings
    print("mcpx_docs_book_guard self-check PASS")


if __name__ == "__main__":
    main()
