#!/usr/bin/env python3
"""Grafana Mimir ingest-storage partition & lag-budget guard (#25375).

Ingester ring instance-ids must end in a numeric partition suffix
(-([0-9]+)$) or partition assignment fails; suffixes must be unique
and agree with any declared partition. The strong-read-consistency
wait budget (20s) must be validated against the Kafka consumer-lag
alert, which has to fire before the wait budget is exhausted.
Compactor concurrency needs a saturation alert and store-gateway
bucket-index sync failures must alert.
"""
import re
import sys

SUFFIX_RE = re.compile(r"-([0-9]+)$")
MAX_WAIT_SECONDS = 20


def audit(config):
    findings = []
    if not isinstance(config, dict) or not config:
        return ["config: none supplied, ingest-storage coverage unverified"]
    ingesters = config.get("ingesters") or []
    if not ingesters:
        findings.append("ingesters: none supplied, partition assignment "
                        "unverified")
    seen = {}
    for ing in ingesters:
        if not isinstance(ing, dict):
            findings.append("ingester: not a mapping")
            continue
        iid = ing.get("instance_id") or ""
        m = SUFFIX_RE.search(str(iid))
        if not m:
            findings.append(f"{iid or 'ingester'}: ring.instance-id lacks "
                            "numeric partition suffix -([0-9]+)$")
            continue
        part = int(m.group(1))
        if part in seen:
            findings.append(f"{iid}: partition {part} also claimed by "
                            f"{seen[part]}")
        seen[part] = iid
        declared = ing.get("partition")
        if declared is not None and declared != part:
            findings.append(f"{iid}: declared partition {declared} != "
                            f"instance-id suffix {part}")
    wait = config.get("strong_read_wait_seconds")
    if wait is None:
        findings.append("strong_read_wait_seconds: unset, strong-read "
                        "wait budget unvalidated")
    elif not isinstance(wait, (int, float)) or wait <= 0:
        findings.append(f"strong_read_wait_seconds={wait!r} not positive")
    elif wait > MAX_WAIT_SECONDS:
        findings.append(f"strong_read_wait_seconds={wait} exceeds the "
                        f"{MAX_WAIT_SECONDS}s budget")
    lag = config.get("kafka_lag_alert_seconds")
    if lag is None:
        findings.append("kafka_lag_alert_seconds: unset, ingester "
                        "consumer lag unalerted")
    elif isinstance(wait, (int, float)) and lag >= wait:
        findings.append(f"kafka lag alert at {lag}s fires no earlier than "
                        f"the {wait}s strong-read wait budget it protects")
    conc = config.get("compactor_concurrency")
    if conc is not None:
        if not isinstance(conc, int) or conc <= 0:
            findings.append(f"compactor_concurrency={conc!r} not a "
                            "positive integer")
        elif not config.get("compactor_saturation_alert"):
            findings.append("compactor: concurrency set without a "
                            "saturation alert")
    if not config.get("store_gateway_bucket_index_sync_alert"):
        findings.append("store-gateway: bucket-index sync failures "
                        "unalerted")
    return findings


def _self_check():
    good = {"ingesters": [{"instance_id": "ingester-0", "partition": 0},
                          {"instance_id": "ingester-1", "partition": 1}],
            "strong_read_wait_seconds": 20,
            "kafka_lag_alert_seconds": 10,
            "compactor_concurrency": 4,
            "compactor_saturation_alert": True,
            "store_gateway_bucket_index_sync_alert": True}
    assert audit(good) == [], audit(good)
    bad = dict(good, ingesters=[{"instance_id": "ingester-a"}])
    assert any("suffix" in f for f in audit(bad)), audit(bad)
    print("mimir_ingest_storage_guard self-check ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
