#!/usr/bin/env python3
"""OTel Collector groupbyattrs / batchprocessor placement lint (#25668).

groupbyattrsprocessor groups by attribute values: grouping by a
high-cardinality key (user id, request id, full URL) explodes the
number of resource groups and memory.  batchprocessor must sit
after grouping/memory-limiting in the pipeline so batches are
formed from bounded, grouped data -- batching first defeats the
grouping and can pin unbounded data in memory.
"""

from __future__ import annotations

HIGH_CARDINALITY_KEYS = {
    "user.id",
    "user_id",
    "request.id",
    "request_id",
    "trace.id",
    "span.id",
    "session.id",
    "url.full",
    "http.url",
    "client.address",
    "enduser.id",
    "messaging.message.id",
}
MAX_GROUP_KEYS = 4


class GroupbyBatchError(ValueError):
    pass


def audit_groupby(config):
    """Findings for a groupbyattrsprocessor config dict."""
    if not isinstance(config, dict):
        raise GroupbyBatchError("config must be a dict")
    findings = []
    keys = config.get("keys") or []
    if not keys:
        findings.append(
            "groupbyattrs with no keys groups nothing; "
            "remove it or name the grouping keys"
        )
    if len(keys) > MAX_GROUP_KEYS:
        findings.append(
            f"{len(keys)} grouping keys exceed the {MAX_GROUP_KEYS}-key "
            "budget; each key multiplies resource-group cardinality"
        )
    for key in keys:
        if key in HIGH_CARDINALITY_KEYS:
            findings.append(
                f"grouping by high-cardinality key {key!r} explodes "
                "resource groups; group by a bounded attribute"
            )
    return findings


def audit_pipeline(processors):
    """Findings for an ordered pipeline processor list."""
    if not isinstance(processors, (list, tuple)):
        raise GroupbyBatchError("processors must be a list")
    names = [str(p).split("/")[0] for p in processors]
    findings = []

    def idx(name):
        return names.index(name) if name in names else None

    batch, group, mem = (idx("batch"), idx("groupbyattrs"), idx("memory_limiter"))
    if batch is not None and group is not None and batch < group:
        findings.append(
            "batchprocessor runs before groupbyattrs; batch after "
            "grouping so batches form from grouped data"
        )
    if mem is not None and batch is not None and mem > batch:
        findings.append(
            "memory_limiter runs after batchprocessor; it must be "
            "first so backpressure sheds load before batching"
        )
    if group is not None and batch is None:
        findings.append(
            "groupbyattrs without a following batchprocessor sends "
            "many small grouped payloads; add batch after it"
        )
    if len(names) != len(set(names)):
        findings.append(
            "duplicate processor in one pipeline; usually a copy-paste error"
        )
    return findings


def _self_check():
    assert audit_groupby({"keys": ["service.name"]}) == []
    assert audit_pipeline(["memory_limiter", "groupbyattrs", "batch"]) == []
    print("otel_groupby_batch_lint self-check ok")


if __name__ == "__main__":
    _self_check()
