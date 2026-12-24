#!/usr/bin/env python3
"""Lint OTel pipelines for cross-node metricstransformprocessor misuse.

Issue #25930: metricstransformprocessor aggregate_labels / combine
rules only aggregate within a single incoming batch. In a gateway
collector ingesting multi-node streams the same label set arrives in
many batches, so aggregation silently under-counts instead of
producing one series. This lint flags aggregating transforms in
gateway/multi-replica deployments (they belong in the per-node agent,
or behind a consistent-hash tier), while leaving per-batch-safe
transforms (rename, update, filter, insert) alone anywhere.
"""

from __future__ import annotations

# Actions whose result depends on seeing every series in one batch.
AGGREGATING_ACTIONS = {"aggregate_labels", "combine", "aggregate_values"}
KNOWN_ACTIONS = AGGREGATING_ACTIONS | {
    "insert",
    "update",
    "rename",
    "filter",
    "delete",
    "toggle_scalar_data_type",
}


def _transforms(config: dict) -> list[tuple[str, dict]]:
    out = []
    for name, proc in (config.get("processors") or {}).items():
        if name.split("/")[0] != "metricstransform":
            continue
        for transform in (proc or {}).get("transforms") or []:
            out.append((name, transform or {}))
    return out


def lint_config(
    config: dict,
    *,
    role: str = "agent",
    replicas: int = 1,
    multi_node_streams: bool = False,
) -> dict:
    """role: agent (per-node) or gateway (shared ingestion tier)."""
    findings: list[str] = []
    if role not in {"agent", "gateway"}:
        findings.append(
            f"unknown collector role {role!r}; cannot judge "
            "batch locality, refusing to pass"
        )
        return {"ok": False, "findings": findings}
    shared = role == "gateway" and (multi_node_streams or replicas > 1)
    for name, transform in _transforms(config):
        metric = transform.get("metric_name") or "<unnamed>"
        for op in transform.get("operations") or []:
            action = (op or {}).get("action")
            if action not in KNOWN_ACTIONS:
                findings.append(
                    f"{name}: {metric}: unknown operation action {action!r}"
                )
                continue
            if action in AGGREGATING_ACTIONS and shared:
                findings.append(
                    f"{name}: {metric}: {action} in a gateway ingesting "
                    "multi-node streams aggregates only within one batch "
                    "and under-counts; move it to the per-node agent or "
                    "behind a consistent-hash tier"
                )
            if action == "aggregate_labels" and not op.get("label_set"):
                findings.append(
                    f"{name}: {metric}: aggregate_labels "
                    "without label_set collapses every label "
                    "into one series"
                )
            if action == "combine" and not transform.get("submatch"):
                findings.append(
                    f"{name}: {metric}: combine without "
                    "submatch matches a single metric name; "
                    "nothing to combine"
                )
    return {"ok": not findings, "findings": findings}


if __name__ == "__main__":
    cfg = {
        "processors": {
            "metricstransform": {
                "transforms": [
                    {
                        "metric_name": "http.requests",
                        "operations": [
                            {"action": "aggregate_labels", "label_set": ["route"]}
                        ],
                    }
                ]
            }
        }
    }
    assert lint_config(cfg, role="agent")["ok"]
    assert not lint_config(cfg, role="gateway", replicas=3, multi_node_streams=True)[
        "ok"
    ]
    print("otel_metricstransform_lint self-check ok")
