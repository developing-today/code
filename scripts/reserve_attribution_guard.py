#!/usr/bin/env python3
"""Guard core for #8925: attribution of a final-reserve burn.

The held final reserve burned +16pp of its weekly window in about an
hour while the designated absorber stayed flat, and the steward ledger
recorded it as observation-only with no issue filed; queue telemetry
carried no model hint, so the consumer could not be named. The earlier
slice judged halting a burn; this core judges attribution: a material
reserve burn must name its consumer, must not hide behind absorber
overflow that did not happen, telemetry coverage must be high enough
to attribute at all, and observation-only is not a disposition.
"""
from __future__ import annotations


def evaluate(window, burn_threshold_pp=2.0, min_coverage=0.5):
    findings = []
    burn = window.get("reserve_burn_pp", 0) or 0
    absorber = window.get("absorber_burn_pp", 0) or 0
    rows = window.get("telemetry_rows", 0) or 0
    hinted = window.get("rows_with_model_hint", 0) or 0
    material = burn > burn_threshold_pp
    if material and not window.get("consumer_named"):
        findings.append({"code": "reserve-burn-unattributed"})
    # An approved deliberate draw is expected to leave the absorber
    # flat; the anomaly is an unapproved burn with no overflow story.
    if material and absorber <= 0.5 and not window.get("approved"):
        findings.append({"code": "reserve-burn-without-absorber-overflow"})
    if material and not window.get("approved"):
        findings.append({"code": "reserve-burn-unapproved"})
    if material and rows == 0:
        findings.append({"code": "burn-without-telemetry"})
    elif rows > 0 and hinted / rows < min_coverage:
        findings.append({"code": "attribution-coverage-low",
                         "coverage": hinted / rows})
    if (material and window.get("ledger_disposition") == "observation-only"
            and not window.get("issue_filed")):
        findings.append({"code": "observation-only-no-issue"})
    return findings


def _self_check():
    quiet = {"reserve_burn_pp": 0, "absorber_burn_pp": 24,
             "telemetry_rows": 260, "rows_with_model_hint": 260,
             "consumer_named": True, "approved": True,
             "ledger_disposition": "issue-filed", "issue_filed": True}
    assert evaluate(quiet) == []
    incident = {"reserve_burn_pp": 16, "absorber_burn_pp": 0,
                "telemetry_rows": 260, "rows_with_model_hint": 0,
                "consumer_named": False, "approved": False,
                "ledger_disposition": "observation-only",
                "issue_filed": False}
    codes = {f["code"] for f in evaluate(incident)}
    assert codes == {"reserve-burn-unattributed",
                     "reserve-burn-without-absorber-overflow",
                     "reserve-burn-unapproved",
                     "attribution-coverage-low",
                     "observation-only-no-issue"}, codes
    print("reserve_attribution_guard self-check PASS")


if __name__ == "__main__":
    _self_check()
