#!/usr/bin/env python3
"""cold-store backup design + nightly run guard (developing-today/code#8833).

Cold-store backup runs nightly over Turso, Supabase, and D1, filing
content-addressed artifacts to Google Drive; a clean nightly run
and restore evidence are distinct claims, neither implied by the
other; shipped Drive path never conflated with proposed R2 design.
"""


def evaluate(plan):
    findings = []
    if not plan.get("nightly_run_scheduled"):
        findings.append("cold-store backup runs nightly")
    if not plan.get("turso_supabase_d1_covered"):
        findings.append("Turso, Supabase, and D1 all covered")
    if not plan.get("artifacts_content_addressed"):
        findings.append("artifacts content-addressed")
    if not plan.get("size_cap_failure_mode_handled"):
        findings.append("dump size-cap failure mode handled (chunked/streamed)")
    if not plan.get("clean_run_recorded"):
        findings.append("nightly run completion recorded")
    if plan.get("restore_claim_without_restore_evidence"):
        findings.append("no restore claim without restore evidence")
    if plan.get("proposed_r2_presented_as_shipped"):
        findings.append("proposed R2 design must not be presented as shipped")
    if not plan.get("followups_filed_separately"):
        findings.append("distinct follow-ups filed as their own issues")
    return findings


GOOD_PLAN = {
    "nightly_run_scheduled": True,
    "turso_supabase_d1_covered": True,
    "artifacts_content_addressed": True,
    "size_cap_failure_mode_handled": True,
    "clean_run_recorded": True,
    "restore_claim_without_restore_evidence": False,
    "proposed_r2_presented_as_shipped": False,
    "followups_filed_separately": True,
}


def main():
    findings = evaluate(GOOD_PLAN)
    assert not findings, findings
    print("cold_store_backup_guard self-check PASS")


if __name__ == "__main__":
    main()
