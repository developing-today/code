#!/usr/bin/env python3
"""Egress budget guard for #5203: measured egress budgets and alerting.

Before the first public cluster workload is exposed, actual WAN
ingress/egress and offload-provider consumption are measured and
compared to the operating envelope. Every series is labelled
measured/estimated/unavailable -- an estimate presented as measured, or
an account-specific unknown silently filled in, fails the guard. The
2 Gbps carrier rate is not a monthly data allowance. Alerts fire at
70% and 85% of the envelope; at 85% optional bulk transfers stop being
admitted, but critical control-plane/backup recovery traffic is never
disabled automatically. Monthly counters must survive router reboots,
and a counter reset must be documented as a gap, not read as zero.
"""

from __future__ import annotations

LABELS = {"measured", "estimated", "unavailable"}
WARN_FRACTION = 0.70
STOP_FRACTION = 0.85


def evaluate(report):
    findings = []
    counters = report.get("wan_counters") or {}
    for direction in ("ingress", "egress"):
        counter = counters.get(direction) or {}
        if not counter.get("source"):
            findings.append(
                {"code": "egress-counter-source-unnamed", "direction": direction}
            )
        if not counter.get("survives_reboot"):
            findings.append(
                {"code": "egress-counter-not-persistent", "direction": direction}
            )
        if counter.get("reset_seen") and not counter.get("gap_documented"):
            findings.append(
                {"code": "egress-counter-reset-undocumented", "direction": direction}
            )
    if report.get("carrier_rate_as_allowance"):
        findings.append({"code": "egress-carrier-rate-as-allowance"})
    for series in report.get("series") or []:
        name = series.get("name")
        label = series.get("label")
        if label not in LABELS:
            findings.append(
                {"code": "egress-series-unlabelled", "series": name, "label": label}
            )
        if label == "measured" and not series.get("source"):
            findings.append({"code": "egress-measured-without-source", "series": name})
        if label == "unavailable" and series.get("value") is not None:
            findings.append({"code": "egress-unavailable-with-value", "series": name})
        if series.get("allowance") is not None and not series.get("allowance_verified"):
            # Account-specific unknowns stay unknown until checked.
            findings.append({"code": "egress-allowance-unverified", "series": name})
    envelope = report.get("envelope_bytes")
    used = report.get("used_bytes")
    if envelope and used is not None:
        fraction = used / envelope
        alerts = report.get("alerts_fired") or []
        if fraction >= WARN_FRACTION and "70" not in alerts:
            findings.append(
                {"code": "egress-warn-alert-missing", "fraction": round(fraction, 4)}
            )
        if fraction >= STOP_FRACTION:
            if "85" not in alerts:
                findings.append(
                    {
                        "code": "egress-stop-alert-missing",
                        "fraction": round(fraction, 4),
                    }
                )
            if report.get("optional_bulk_admitted"):
                findings.append({"code": "egress-bulk-admitted-over-stop"})
            if report.get("critical_traffic_disabled"):
                findings.append({"code": "egress-critical-traffic-disabled"})
    return findings


def self_check():
    counter = {"source": "edge-router snmp ifHCOutOctets", "survives_reboot": True}
    good = {
        "wan_counters": {"ingress": dict(counter), "egress": dict(counter)},
        "series": [
            {
                "name": "cloudflare-origin-bytes",
                "label": "measured",
                "source": "cloudflare analytics",
                "value": 10,
                "allowance": None,
                "allowance_verified": False,
            }
        ],
        "envelope_bytes": 1000,
        "used_bytes": 100,
        "alerts_fired": [],
    }
    assert evaluate(good) == []
    assert evaluate({}) != []
    return True


if __name__ == "__main__":
    self_check()
    print("egress_budget_guard self-check OK")
