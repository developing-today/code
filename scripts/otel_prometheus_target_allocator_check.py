#!/usr/bin/env python3
"""Prometheusreceiver Target Allocator deployment validation.

Issue #25962: a multi-replica prometheusreceiver pool without the
OpenTelemetry Target Allocator scrapes every target from every
replica (duplicate series, multiplied load). Pairing the allocator
with Prometheus $SHARD-style relabel sharding double-shards and drops
targets. Stateful metric processors downstream of a load-balanced
pool see partial series unless a consistent-hash gateway tier pins a
series to one collector. This check validates the three together.
"""

from __future__ import annotations

# Processors whose output is wrong when a series is split across replicas.
STATEFUL_PROCESSORS = {
    "metricstransform",
    "groupbytrace",
    "cumulativetodelta",
    "deltatorate",
    "groupbyattrs",
    "probabilisticsampler",
}
ALLOCATOR_STRATEGIES = {"consistent-hashing", "least-weighted", "per-node"}


def _uses_shard_relabel(receiver: dict) -> bool:
    text = str(receiver)
    return "$SHARD" in text or "hashmod" in text


def check_deployment(spec: dict) -> dict:
    """spec: replicas, receiver (prometheus config dict),
    target_allocator {enabled, allocation_strategy},
    processors [names], consistent_hash_gateway bool."""
    findings: list[str] = []
    replicas = spec.get("replicas", 1)
    if not isinstance(replicas, int) or isinstance(replicas, bool) or replicas < 1:
        return {
            "ok": False,
            "findings": [
                f"replicas {replicas!r} is not a positive "
                "integer; pool shape unknown, refusing"
            ],
        }
    allocator = spec.get("target_allocator") or {}
    ta_enabled = bool(allocator.get("enabled"))
    receiver = spec.get("receiver") or {}

    if replicas > 1 and not ta_enabled:
        findings.append(
            f"prometheusreceiver pool of {replicas} replicas without the "
            "Target Allocator; every replica scrapes every target"
        )
    if ta_enabled:
        strategy = allocator.get("allocation_strategy")
        if strategy not in ALLOCATOR_STRATEGIES:
            findings.append(
                f"target allocator allocation_strategy "
                f"{strategy!r} not one of "
                f"{sorted(ALLOCATOR_STRATEGIES)}"
            )
        if _uses_shard_relabel(receiver):
            findings.append(
                "Target Allocator paired with $SHARD/hashmod relabel "
                "sharding; double-sharding drops targets, remove one"
            )
    stateful = [
        p
        for p in spec.get("processors") or []
        if str(p).split("/")[0] in STATEFUL_PROCESSORS
    ]
    if replicas > 1 and stateful and not spec.get("consistent_hash_gateway"):
        findings.append(
            f"stateful processors {stateful} behind a {replicas}-replica "
            "pool without a consistent-hash gateway tier; series split "
            "across replicas produce partial aggregates"
        )
    return {"ok": not findings, "findings": findings}


if __name__ == "__main__":
    good = {
        "replicas": 3,
        "receiver": {"config": {}},
        "target_allocator": {
            "enabled": True,
            "allocation_strategy": "consistent-hashing",
        },
        "processors": ["metricstransform"],
        "consistent_hash_gateway": True,
    }
    assert check_deployment(good)["ok"]
    assert not check_deployment({"replicas": 3})["ok"]
    print("otel_prometheus_target_allocator_check self-check ok")
