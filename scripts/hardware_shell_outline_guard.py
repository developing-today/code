#!/usr/bin/env python3
"""Guard for the id hardware-shell outline step (code#6298).

The v3 outline is only ready when its entry condition is met, the Phase 14
principles are carried, open questions for Drew are explicit, and follow-up
work is filed as linked issues rather than left as prose.
"""

from __future__ import annotations

PRINCIPLES = {
    "local-first",
    "hostable-any-scale",
    "p2p-equals-hosted",
    "hosted-is-backstop",
}
SHELL_DUTIES = {"join-world", "show-screen", "send-input"}


def evaluate(record: dict) -> list[str]:
    findings: list[str] = []
    if record.get("dissolved_into_previous"):
        if not record.get("closed_with_drop_note"):
            findings.append("dissolved step must close with a drop-rule note")
        return findings
    if not (
        record.get("v2_design_written")
        and record.get("v2_questions_answered_or_deferred")
    ):
        findings.append("entry condition unmet: v2 design/questions open")
    missing = SHELL_DUTIES - set(record.get("duties") or [])
    if missing:
        findings.append(f"shell duties missing: {sorted(missing)}")
    if not record.get("same_contract"):
        findings.append("hardware shell not on the same shell contract")
    missing_p = PRINCIPLES - set(record.get("principles") or [])
    if missing_p:
        findings.append(f"phase-14 principles missing: {sorted(missing_p)}")
    if not record.get("non_goals"):
        findings.append("non-goals not recorded")
    if record.get("open_questions") and not record.get("drew_questions_listed"):
        findings.append("open questions not listed for Drew's ruling")
    if record.get("followups_as_prose_only"):
        findings.append("follow-ups left as prose, not linked issues")
    if not record.get("sibling_iterations_linked"):
        findings.append("sibling phase-14 iterations not linked")
    return findings


def _self_check() -> None:
    good = {
        "v2_design_written": True,
        "v2_questions_answered_or_deferred": True,
        "duties": sorted(SHELL_DUTIES),
        "same_contract": True,
        "principles": sorted(PRINCIPLES),
        "non_goals": ["no local world hosting on ESP32"],
        "open_questions": ["display class?"],
        "drew_questions_listed": True,
        "followups_as_prose_only": False,
        "sibling_iterations_linked": True,
    }
    assert evaluate(good) == []
    assert evaluate({}) != []
    print("hardware_shell_outline_guard self-check OK")


if __name__ == "__main__":
    _self_check()
