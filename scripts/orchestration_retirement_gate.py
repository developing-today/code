#!/usr/bin/env python3
"""Retirement gate for #2155: fold orchestration-pass residue, then retire.

Retirement is the LAST step, gated, never first. The gate refuses to
bless disabling orchestration-pass until: operational residue is owned
by stewardship-cycle, macro residue by program-tending, the project
reconcile access gate is verified (program-tending once reported the
board unreadable while orchestration-pass reconciled fine), one
evidenced run per receiving job exists, the job is disabled -- never
deleted, rollback is re-enabling -- the fleet-watchdog roster is
updated in the same pass, and the two post-retirement check-ins show
no triage gap (carry lists still produced, reconcile still applied, no
duty from the residue map unowned).
"""

from __future__ import annotations

OPERATIONAL_RESIDUE = {
    "cross-queue-priority",
    "stuck-work-escalation",
    "needs-drew-list",
    "needs-orchestrator-list",
}
MACRO_RESIDUE = {"goal-measurement-rollup", "project-reconcile"}


def evaluate(record):
    findings = []
    owners = record.get("residue_owners") or {}
    for duty in sorted(OPERATIONAL_RESIDUE):
        if owners.get(duty) != "stewardship-cycle":
            findings.append(
                {
                    "code": "retire-operational-residue-unowned",
                    "duty": duty,
                    "owner": owners.get(duty),
                }
            )
    for duty in sorted(MACRO_RESIDUE):
        if owners.get(duty) != "program-tending":
            findings.append(
                {
                    "code": "retire-macro-residue-unowned",
                    "duty": duty,
                    "owner": owners.get(duty),
                }
            )
    # The reconcile duty only moves if program-tending can actually read
    # the board through the same access path.
    if owners.get("project-reconcile") == "program-tending" and not record.get(
        "project_reconcile_access_verified"
    ):
        findings.append({"code": "retire-reconcile-access-unverified"})
    evidence = record.get("evidence_runs") or {}
    for job in ("stewardship-cycle", "program-tending"):
        if not evidence.get(job):
            findings.append({"code": "retire-no-evidence-run", "job": job})
    state = record.get("orchestration_pass_state")
    if state == "deleted":
        findings.append({"code": "retire-deleted-not-disabled"})
    elif state == "disabled":
        # Disabling before the gates above pass is retirement-first.
        if findings:
            findings.append({"code": "retire-disabled-before-gates"})
        if not record.get("watchdog_roster_updated"):
            findings.append({"code": "retire-watchdog-roster-stale"})
        check_ins = record.get("post_retirement_check_ins") or []
        if len(check_ins) < 2:
            findings.append(
                {"code": "retire-check-ins-incomplete", "count": len(check_ins)}
            )
        for index, check_in in enumerate(check_ins):
            if not check_in.get("carry_lists_produced"):
                findings.append(
                    {"code": "retire-carry-lists-missing", "check_in": index}
                )
            if not check_in.get("project_reconcile_applied"):
                findings.append(
                    {"code": "retire-reconcile-not-applied", "check_in": index}
                )
            if check_in.get("unowned_duties"):
                findings.append(
                    {
                        "code": "retire-unowned-duties",
                        "check_in": index,
                        "duties": list(check_in["unowned_duties"]),
                    }
                )
    elif state not in ("enabled", None):
        findings.append({"code": "retire-unknown-state", "state": state})
    return findings


def self_check():
    owners = {duty: "stewardship-cycle" for duty in OPERATIONAL_RESIDUE}
    owners.update({duty: "program-tending" for duty in MACRO_RESIDUE})
    good = {
        "residue_owners": owners,
        "project_reconcile_access_verified": True,
        "evidence_runs": {"stewardship-cycle": "run-1", "program-tending": "run-2"},
        "orchestration_pass_state": "disabled",
        "watchdog_roster_updated": True,
        "post_retirement_check_ins": [
            {
                "carry_lists_produced": True,
                "project_reconcile_applied": True,
                "unowned_duties": [],
            },
            {
                "carry_lists_produced": True,
                "project_reconcile_applied": True,
                "unowned_duties": [],
            },
        ],
    }
    assert evaluate(good) == []
    assert evaluate({}) != []
    return True


if __name__ == "__main__":
    self_check()
    print("orchestration_retirement_gate self-check OK")
