#!/usr/bin/env python3
"""OTel Collector metric-identity lint + resourceprocessor check.

Issue #27011: flag pipelines that mutate metric identity attributes
(service.name, service.namespace, service.instance.id, host.name),
metric name/unit collisions across pipelines sharing an exporter, and
resource-attribute edits done in the attributes processor instead of
the resource processor (the resourceprocessor migration check).
"""

from __future__ import annotations

IDENTITY_KEYS = {
    "service.name",
    "service.namespace",
    "service.instance.id",
    "host.name",
}
MUTATING_ACTIONS = {"delete", "upsert", "update", "insert", "extract"}


def _processor_actions(proc: dict) -> list[dict]:
    return proc.get("actions") or []


def lint_collector_config(config: dict) -> dict:
    findings: list[str] = []
    processors = config.get("processors") or {}
    pipelines = (config.get("service") or {}).get("pipelines") or {}

    # Per-processor checks.
    for name, proc in processors.items():
        kind = name.split("/")[0]
        for action in _processor_actions(proc):
            key = action.get("key")
            act = action.get("action")
            if kind == "attributes" and key in IDENTITY_KEYS:
                findings.append(
                    f"{name}: attributes processor edits resource identity "
                    f"key {key!r}; migrate to the resource processor"
                )
            if (
                kind == "resource"
                and key in IDENTITY_KEYS
                and act in MUTATING_ACTIONS
                and not action.get("from_attribute")
            ):
                findings.append(
                    f"{name}: resource processor {act} on identity key "
                    f"{key!r} without from_attribute source"
                )

    # Cross-pipeline metric identity collisions per exporter.
    by_exporter: dict[str, dict[str, str]] = {}
    for pipe_name, pipe in pipelines.items():
        metrics = pipe.get("metrics") or {}
        for exporter in pipe.get("exporters") or []:
            seen = by_exporter.setdefault(exporter, {})
            for metric, unit in metrics.items():
                if metric in seen and seen[metric] != unit:
                    findings.append(
                        f"exporter {exporter}: metric {metric!r} unit "
                        f"collision {seen[metric]!r} vs {unit!r} "
                        f"(pipeline {pipe_name})"
                    )
                seen.setdefault(metric, unit)

    return {"ok": not findings, "findings": findings}


if __name__ == "__main__":
    demo = lint_collector_config(
        {
            "processors": {
                "resource": {
                    "actions": [
                        {
                            "key": "service.name",
                            "action": "upsert",
                            "from_attribute": "k8s.pod.name",
                        }
                    ]
                }
            },
            "service": {
                "pipelines": {
                    "metrics": {
                        "exporters": ["otlp"],
                        "metrics": {"http.requests": "1"},
                    }
                }
            },
        }
    )
    print("otel_metric_identity_lint: ok =", demo["ok"])
