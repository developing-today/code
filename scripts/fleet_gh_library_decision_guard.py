#!/usr/bin/env python3
"""fleet gh library-surface decision guard (#10974).

Step 2.3 of #9016 is a decision step: build the crate with the
consumer set that justifies it named, or close with evidence the
verb surface is sufficient. Either way the decision record must be
complete, linked from #9016, and no consumer may regress to raw gh
for covered calls.
"""

from __future__ import annotations


def validate(decision: dict) -> list[str]:
    findings = []
    outcome = decision.get("outcome")
    if outcome not in ("build-library", "verb-sufficient"):
        findings.append("decision outcome missing or unknown")
    if not decision.get("steps_2_1_2_2_landed"):
        findings.append("decision taken before steps 2.1/2.2 landed")
    if outcome == "build-library":
        if not decision.get("consumers"):
            findings.append("build decision without a named consumer set")
        if not decision.get("crate"):
            findings.append("build decision without a crate")
        if not decision.get("linked_domains"):
            findings.append("no existing fleet domain links the crate")
    if outcome == "verb-sufficient":
        if not decision.get("sufficiency_evidence"):
            findings.append("verb-sufficient close without evidence")
        if decision.get("unmet_consumer_need"):
            findings.append("verb claimed sufficient with an unmet consumer need")
    if decision.get("raw_gh_regressions"):
        findings.append("consumer regressed to raw gh for covered calls")
    if not decision.get("recorded_on_parent"):
        findings.append("decision not recorded on #9016 step list")
    if not decision.get("evidence_link"):
        findings.append("evidence link missing")
    return findings


def _good() -> dict:
    return {
        "outcome": "verb-sufficient",
        "steps_2_1_2_2_landed": True,
        "sufficiency_evidence": "all consumers shell to the verb; no in-process need",
        "recorded_on_parent": True,
        "evidence_link": "#10974",
    }


def main() -> int:
    assert validate(_good()) == []
    bad = _good()
    bad["raw_gh_regressions"] = ["fleet-queue"]
    assert any("raw gh" in f for f in validate(bad))
    print("fleet_gh_library_decision_guard self-check ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
