#!/usr/bin/env python3
"""Globalping outside-in availability watch guard (developing-today/code#8835).

Outside-in watch: hourly HTTP/ping probes of public pages from
outside our own network (Globalping), silent unless something is
down; inside-out checks alone never prove public availability.
"""


def evaluate(plan):
    findings = []
    if not plan.get("probes_from_outside_own_network"):
        findings.append("probes must originate outside our own network")
    if not plan.get("hourly_cadence"):
        findings.append("probe cadence hourly")
    if not plan.get("http_and_ping_probes"):
        findings.append("both HTTP and ping probes")
    if not plan.get("public_pages_covered"):
        findings.append("fleet public pages covered by probes")
    if not plan.get("silent_unless_down"):
        findings.append("silent unless something is down")
    if not plan.get("down_alert_names_target"):
        findings.append("down alert names the failing target")
    if plan.get("inside_out_only_claim"):
        findings.append("inside-out checks alone must not claim public availability")
    if not plan.get("api_token_filed_not_committed"):
        findings.append("Globalping API token filed in secrets, never committed")
    return findings


GOOD_PLAN = {
    "probes_from_outside_own_network": True,
    "hourly_cadence": True,
    "http_and_ping_probes": True,
    "public_pages_covered": True,
    "silent_unless_down": True,
    "down_alert_names_target": True,
    "inside_out_only_claim": False,
    "api_token_filed_not_committed": True,
}


def main():
    findings = evaluate(GOOD_PLAN)
    assert not findings, findings
    print("globalping_outside_in_watch_guard self-check PASS")


if __name__ == "__main__":
    main()
