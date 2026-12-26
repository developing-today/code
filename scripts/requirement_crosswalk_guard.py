#!/usr/bin/env python3
"""Requirement crosswalk & current-state census guard (#9198, lane JJ).

Pure reference model for the design mill's first deliverable: every
requirement statement is classified exactly once against a pinned commit,
with evidence linked to real code/tests/issues. Superseded needs a
rationale, blocked needs a named blocker, unverified never counts as
covered, and requirements whose ownership differs from the historical
charter are flagged rather than silently re-owned. The census itself
(reading the corpus) remains on the umbrella.
"""

import re

CLASSIFICATIONS = frozenset(
    {
        "verified_existing",
        "partially_implemented",
        "open_implementation",
        "design_only",
        "research",
        "superseded",
        "blocked",
        "unverified",
    }
)
COVERED = frozenset({"verified_existing"})
_PIN = re.compile(r"^[0-9a-f]{40}$")


class CrosswalkError(ValueError):
    pass


class Crosswalk:
    def __init__(self, pinned_commit):
        if not _PIN.match(pinned_commit or ""):
            raise CrosswalkError("crosswalk must pin the inspected commit (40-hex sha)")
        self.pinned_commit = pinned_commit
        self.entries = {}

    def add(
        self,
        req_id,
        classification,
        *,
        source,
        evidence=None,
        rationale=None,
        blocker=None,
        owner=None,
        charter_owner=None,
    ):
        if req_id in self.entries:
            raise CrosswalkError(f"duplicate requirement {req_id!r}")
        if classification not in CLASSIFICATIONS:
            raise CrosswalkError(f"unknown classification {classification!r}")
        if not source:
            raise CrosswalkError("every statement names its source document")
        if (
            classification in ("verified_existing", "partially_implemented")
            and not evidence
        ):
            raise CrosswalkError(
                f"{classification} requires evidence linked to code/tests/issues"
            )
        if classification == "superseded" and not rationale:
            raise CrosswalkError("superseded requires a rationale")
        if classification == "blocked" and not blocker:
            raise CrosswalkError("blocked requires a named blocker")
        entry = {
            "id": req_id,
            "classification": classification,
            "source": source,
            "evidence": evidence,
            "rationale": rationale,
            "blocker": blocker,
            "owner": owner,
            "charter_owner": charter_owner,
            "ownership_differs": bool(
                owner and charter_owner and owner != charter_owner
            ),
        }
        self.entries[req_id] = entry
        return entry

    def census(self):
        counts = {name: 0 for name in sorted(CLASSIFICATIONS)}
        for entry in self.entries.values():
            counts[entry["classification"]] += 1
        return counts

    def coverage(self):
        """Covered share; superseded leaves the denominator, unverified
        never counts as covered."""
        live = [e for e in self.entries.values() if e["classification"] != "superseded"]
        if not live:
            return 1.0
        covered = sum(1 for e in live if e["classification"] in COVERED)
        return covered / len(live)

    def ownership_flags(self):
        return sorted(e["id"] for e in self.entries.values() if e["ownership_differs"])


def _self_check():
    x = Crosswalk("a" * 40)
    x.add("R1", "verified_existing", source="charter", evidence="PR #1")
    x.add("R2", "superseded", source="handoff", rationale="replaced")
    assert x.coverage() == 1.0
    assert x.census()["verified_existing"] == 1
    print("requirement_crosswalk_guard self-check ok")


if __name__ == "__main__":
    _self_check()
