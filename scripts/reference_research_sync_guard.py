#!/usr/bin/env python3
"""Guard for reference/research sync on publish (code#22125, IDEA-0072).

A public-surface change updates the affected reference chapter in
the same change, and the combined Pages build is verified against
the deployed artifact including a deep research link. One live
witness route does not certify the general policy.
"""

from __future__ import annotations

SURFACES = {"crate", "capability", "host_profile", "protocol"}


def evaluate(record: dict) -> list[str]:
    findings: list[str] = []
    surfaces = set(record.get("changed_surfaces") or [])
    unknown = surfaces - SURFACES
    if unknown:
        findings.append(f"unknown changed surfaces: {sorted(unknown)}")
    if surfaces and not record.get("reference_chapter_updated_same_change"):
        findings.append("reference chapter not updated in same change")
    if surfaces and not record.get("affected_chapters_named"):
        findings.append("affected reference chapters not named")
    if not record.get("pages_build_verified"):
        findings.append("combined Pages build not verified")
    if not record.get("deployed_artifact_checked"):
        findings.append("deployed artifact not checked")
    link = record.get("deep_research_link") or {}
    if not link.get("url") or "#" not in str(link.get("url", "")):
        findings.append("deep research link with anchor missing")
    if link.get("status") != 200:
        findings.append("deep research link did not return 200")
    if not link.get("anchor_present"):
        findings.append("deep research link anchor not present in deployed page")
    if record.get("single_witness_claimed_as_policy"):
        findings.append("single witness route claimed as general policy")
    if not record.get("inventory_entry_updated"):
        findings.append("inventory entry not updated in same pass")
    return findings


def _self_check() -> None:
    good = {
        "changed_surfaces": ["protocol"],
        "reference_chapter_updated_same_change": True,
        "affected_chapters_named": ["operations/services"],
        "pages_build_verified": True,
        "deployed_artifact_checked": True,
        "deep_research_link": {
            "url": "https://example.test/research.html#anchor",
            "status": 200,
            "anchor_present": True,
        },
        "inventory_entry_updated": True,
    }
    assert evaluate(good) == []
    assert evaluate({}) != []
    print("reference_research_sync_guard self-check OK")


if __name__ == "__main__":
    _self_check()
