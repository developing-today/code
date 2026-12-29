#!/usr/bin/env python3
"""Queue-broker edge recovery guard (#26532, lane OT slice).

Broker-local health must never mask a dead tunnel edge: edge probe is
separate, a bounded outage triggers restart, restart failure escalates
naming the layer, and recovery needs an edge-level success. Pure
validator; umbrella stays open for live watchdog wiring.
"""

import sys

MAX_DETECT_S = 900


def validate(r):
    f = []
    if not isinstance(r, dict):
        return ["record-not-object"]
    if r.get("edge_probe") not in ("public-https", "external-https"):
        f.append("edge-probe-not-external")
    if r.get("broker_local_probe_masks_edge") is not False:
        f.append("local-health-masks-edge")
    d = r.get("detect_within_s")
    if not isinstance(d, (int, float)) or isinstance(d, bool) or d <= 0:
        f.append("detect-bound-missing")
    elif d > MAX_DETECT_S:
        f.append("detect-bound-over")
    if r.get("restart_on_edge_down") is not True:
        f.append("no-restart-on-edge-down")
    att = r.get("max_restart_attempts")
    if not isinstance(att, (int, float)) or isinstance(att, bool) or att < 1:
        f.append("restart-attempts-unbounded")
    elif att > 5:
        f.append("restart-attempts-over-bound")
    if r.get("escalate_after_failed_restart") not in ("page", "alert-and-page"):
        f.append("no-escalation-after-restart")
    if r.get("escalation_names_layer") is not True:
        f.append("escalation-layer-unnamed")
    if r.get("recovery_proof") not in ("edge-200", "edge-claim-roundtrip"):
        f.append("recovery-proof-not-edge")
    return f


GOOD = {
    "edge_probe": "public-https",
    "broker_local_probe_masks_edge": False,
    "detect_within_s": 300,
    "restart_on_edge_down": True,
    "max_restart_attempts": 3,
    "escalate_after_failed_restart": "page",
    "escalation_names_layer": True,
    "recovery_proof": "edge-claim-roundtrip",
}


def main():
    x = validate(GOOD)
    if x:
        print("FAIL", x)
        return 1
    print("queue_broker_edge_recovery_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
