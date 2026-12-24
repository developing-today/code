#!/usr/bin/env python3
"""OTel Collector metric-identity lint (#27011).

Flags ``resourceprocessor`` delete/update rules that target identifying
resource attributes on cumulative metric pipelines.  Cumulative series are
identified by their resource attributes: deleting or rewriting e.g.
``k8s.pod.name`` or ``service.instance.id`` mid-stream silently merges
distinct series (or splits one series into two), corrupting rate/delta
computation downstream.  Also tracks migration from ``resourceprocessor``
to ``transformprocessor`` so remaining legacy processors stay visible.

Input is a parsed Collector config (dict, e.g. from JSON).  Pure stdlib;
no YAML dependency -- callers parse YAML themselves.
"""
from __future__ import annotations

import json
import sys

# Attributes that identify a single emitting instance.  Removing or
# rewriting any of these on a cumulative pipeline changes series identity.
IDENTIFYING_ATTRIBUTES = frozenset({
    "k8s.pod.name",
    "k8s.pod.uid",
    "service.instance.id",
    "container.id",
    "host.id",
    "process.pid",
})

# Actions that destroy or rewrite an existing identity value.  ``insert``
# only sets a value when absent, so it cannot merge existing series.
DESTRUCTIVE_ACTIONS = frozenset({"delete", "update", "upsert"})


def _processor_type(name: str) -> str:
    return name.split("/", 1)[0]


def _pipelines(config: dict) -> dict:
    service = config.get("service") or {}
    return service.get("pipelines") or {}


def _is_cumulative(pipeline: dict) -> bool:
    # Cumulative is the OTLP default temporality; only an explicit delta
    # declaration makes identity rewrites survivable.
    return str(pipeline.get("temporality", "cumulative")).lower() != "delta"


def lint_config(config: dict) -> list[dict]:
    """Return findings: {severity, code, processor, pipeline, message}."""
    findings: list[dict] = []
    processors = config.get("processors") or {}
    pipelines = _pipelines(config)

    # Which pipelines use each processor, and are any of them cumulative
    # metric pipelines?
    usage: dict[str, list[tuple[str, bool]]] = {}
    for pipe_name, pipe in pipelines.items():
        pipe = pipe or {}
        is_metric = pipe_name.split("/", 1)[0] == "metrics"
        for proc in pipe.get("processors") or []:
            usage.setdefault(proc, []).append(
                (pipe_name, is_metric and _is_cumulative(pipe)))

    for name, body in processors.items():
        if _processor_type(name) != "resource":
            continue
        body = body or {}
        used_in = usage.get(name, [])
        cumulative_pipes = [p for p, cum in used_in if cum]
        findings.append({
            "severity": "info",
            "code": "resourceprocessor-migration",
            "processor": name,
            "pipeline": None,
            "message": (
                f"{name}: still on resourceprocessor; "
                "migrate to transformprocessor"),
        })
        for rule in body.get("attributes") or []:
            key = rule.get("key")
            action = str(rule.get("action", "")).lower()
            if key not in IDENTIFYING_ATTRIBUTES:
                continue
            if action not in DESTRUCTIVE_ACTIONS:
                continue
            if cumulative_pipes:
                for pipe in cumulative_pipes:
                    findings.append({
                        "severity": "error",
                        "code": "metric-identity-destroyed",
                        "processor": name,
                        "pipeline": pipe,
                        "message": (
                            f"{name}: action {action!r} on identifying "
                            f"attribute {key!r} in cumulative metric "
                            f"pipeline {pipe!r} merges/splits series"),
                    })
            elif used_in:
                findings.append({
                    "severity": "warning",
                    "code": "identity-rewrite-non-cumulative",
                    "processor": name,
                    "pipeline": used_in[0][0],
                    "message": (
                        f"{name}: action {action!r} on identifying "
                        f"attribute {key!r} outside cumulative metrics; "
                        "verify this is intentional"),
                })
            else:
                findings.append({
                    "severity": "warning",
                    "code": "identity-rewrite-unused-processor",
                    "processor": name,
                    "pipeline": None,
                    "message": (
                        f"{name}: destructive action {action!r} on "
                        f"identifying attribute {key!r} in a processor "
                        "no pipeline references"),
                })
    return findings


def errors(findings: list[dict]) -> list[dict]:
    return [f for f in findings if f["severity"] == "error"]


def main(argv: list[str]) -> int:
    if len(argv) > 1:
        with open(argv[1], encoding="utf-8") as fh:
            config = json.load(fh)
    else:
        config = {
            "processors": {
                "resource/drop-pod": {"attributes": [
                    {"key": "k8s.pod.name", "action": "delete"}]},
            },
            "service": {"pipelines": {
                "metrics": {"processors": ["resource/drop-pod"]}}},
        }
    findings = lint_config(config)
    for f in findings:
        print(f"{f['severity']}: {f['code']}: {f['message']}")
    return 1 if errors(findings) else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
