#!/usr/bin/env python3
"""Guard core for #14048: push delivery ledger reconciliation.

Dark push delivery hid because subscriptions, incidents, and sends were
never reconciled. This core cross-checks the three ledgers: every aged
incident has a send, sends name live endpoints, gone endpoints are
pruned, and delivered never appears without a send behind it.
"""

from __future__ import annotations

SEND_DEADLINE_S = 3600
STALE_SUB_S = 30 * 86400


def evaluate(subscriptions, incidents, sends, now):
    findings = []
    endpoints = {s.get("endpoint") for s in subscriptions}
    sent_incidents = set()
    for send in sends:
        sent_incidents.add(send.get("incident_id"))
        if send.get("endpoint") not in endpoints:
            findings.append(
                {
                    "code": "send-to-unknown-endpoint",
                    "incident_id": send.get("incident_id"),
                }
            )
        if send.get("status") == "gone" and send.get("endpoint") in endpoints:
            findings.append(
                {
                    "code": "gone-endpoint-still-subscribed",
                    "incident_id": send.get("incident_id"),
                }
            )
    pending = False
    for incident in incidents:
        iid = incident.get("id")
        if incident.get("delivered"):
            if iid not in sent_incidents:
                findings.append({"code": "delivered-without-send", "incident_id": iid})
        else:
            pending = True
            if (
                iid not in sent_incidents
                and now - incident.get("created_at", now) > SEND_DEADLINE_S
            ):
                findings.append({"code": "incident-no-send", "incident_id": iid})
    if pending:
        for sub in subscriptions:
            if now - sub.get("last_seen_at", now) > STALE_SUB_S:
                findings.append({"code": "stale-subscription", "incident_id": None})
    if pending and not subscriptions:
        findings.append({"code": "no-subscriptions-with-pending", "incident_id": None})
    return findings


def _self_check():
    subs = [{"endpoint": "e1", "last_seen_at": 100}]
    inc = [{"id": "i1", "created_at": 0, "delivered": True}]
    sends = [{"incident_id": "i1", "endpoint": "e1", "status": "ok", "at": 10}]
    assert evaluate(subs, inc, sends, now=100) == []
    assert {
        f["code"]
        for f in evaluate(
            [], [{"id": "i2", "created_at": 0, "delivered": False}], [], now=100000
        )
    } == {"incident-no-send", "no-subscriptions-with-pending"}
    print("push_delivery_ledger_guard self-check ok")


if __name__ == "__main__":
    _self_check()
