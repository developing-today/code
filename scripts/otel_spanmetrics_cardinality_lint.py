#!/usr/bin/env python3
"""OTel spanmetricsconnector cardinality lint rule (#26476).

Static validator for a Collector config (already parsed into a dict,
e.g. from YAML/JSON by the caller; stdlib only, so no YAML parser here).

Rules, from the issue (G310-G312):
- A spanmetrics connector that includes custom span attributes via
  ``dimensions`` must bound the resulting series cardinality with
  ``aggregation_cardinality_limit`` and/or ``exclude_dimensions``;
  unbounded custom dimensions are how spanmetrics melts a TSDB.
- ``self_time: true`` is only meaningful when complete traces reach the
  connector, so every traces pipeline exporting to it must run a
  ``groupbytrace`` processor upstream of the connector.
- The connector must actually be wired: exporter of a traces pipeline
  and receiver of a metrics pipeline, or it silently does nothing.

Source supplement: research-supplement-otel-spanmetricsconnector-21513-b236-v1
Refs #21513, #18437, #20785.
"""

from __future__ import annotations

import json
import sys
from dataclasses import dataclass

# Dimensions spanmetrics always emits; re-listing them in `dimensions`
# adds nothing and usually means the author meant a custom attribute.
DEFAULT_DIMENSIONS = frozenset(
    {
        "service.name",
        "span.name",
        "span.kind",
        "status.code",
    }
)
# Above this a cardinality limit is a limit in name only.
CARDINALITY_WARN_ABOVE = 10_000


@dataclass(frozen=True)
class Finding:
    severity: str  # "error" | "warning"
    code: str
    message: str


def _is_spanmetrics(name: str) -> bool:
    return name == "spanmetrics" or name.startswith("spanmetrics/")


def _is_groupbytrace(name: str) -> bool:
    return name == "groupbytrace" or name.startswith("groupbytrace/")


def _dimension_names(connector: dict, findings: list[Finding]) -> list[str]:
    names: list[str] = []
    for entry in connector.get("dimensions") or []:
        if isinstance(entry, str):
            name = entry
        elif isinstance(entry, dict):
            name = entry.get("name")
        else:
            name = None
        if not name or not isinstance(name, str):
            findings.append(
                Finding(
                    "error",
                    "dimension-without-name",
                    f"dimensions entry {entry!r} has no string name",
                )
            )
            continue
        if name in names:
            findings.append(
                Finding(
                    "error",
                    "duplicate-dimension",
                    f"dimension {name!r} listed more than once",
                )
            )
        if name in DEFAULT_DIMENSIONS:
            findings.append(
                Finding(
                    "warning",
                    "default-dimension-relisted",
                    f"dimension {name!r} is emitted by default; "
                    "listing it adds no series split",
                )
            )
        names.append(name)
    return names


def _check_connector(name: str, connector: dict, findings: list[Finding]) -> None:
    if not isinstance(connector, dict):
        findings.append(
            Finding(
                "error",
                "connector-not-a-mapping",
                f"connector {name!r} is not a mapping",
            )
        )
        return
    dimensions = _dimension_names(connector, findings)
    custom = [d for d in dimensions if d not in DEFAULT_DIMENSIONS]
    limit = connector.get("aggregation_cardinality_limit")
    exclude = connector.get("exclude_dimensions") or []
    if limit is not None:
        if isinstance(limit, bool) or not isinstance(limit, int) or limit <= 0:
            findings.append(
                Finding(
                    "error",
                    "bad-cardinality-limit",
                    f"{name}: aggregation_cardinality_limit must be a "
                    f"positive integer, got {limit!r}",
                )
            )
            limit = None
        elif limit > CARDINALITY_WARN_ABOVE:
            findings.append(
                Finding(
                    "warning",
                    "cardinality-limit-huge",
                    f"{name}: aggregation_cardinality_limit={limit} is "
                    "effectively unbounded for spanmetrics",
                )
            )
    if not isinstance(exclude, list) or not all(isinstance(e, str) for e in exclude):
        findings.append(
            Finding(
                "error",
                "bad-exclude-dimensions",
                f"{name}: exclude_dimensions must be a list of strings",
            )
        )
        exclude = []
    overlap = sorted(set(exclude) & set(dimensions))
    if overlap:
        findings.append(
            Finding(
                "error",
                "dimension-included-and-excluded",
                f"{name}: dimensions both included and excluded: {overlap}",
            )
        )
    if custom and limit is None and not exclude:
        findings.append(
            Finding(
                "error",
                "unbounded-custom-dimensions",
                f"{name}: custom dimensions {custom} with neither "
                "aggregation_cardinality_limit nor exclude_dimensions; "
                "series cardinality is unbounded",
            )
        )
    histogram = connector.get("histogram") or {}
    buckets = (
        histogram.get("explicit", {}).get("buckets")
        if isinstance(histogram, dict)
        else None
    )
    if buckets is not None:
        if (
            not isinstance(buckets, list)
            or not buckets
            or any(
                isinstance(b, bool) or not isinstance(b, (int, float)) or b <= 0
                for b in buckets
            )
            or any(b2 <= b1 for b1, b2 in zip(buckets, buckets[1:]))
        ):
            findings.append(
                Finding(
                    "error",
                    "bad-histogram-buckets",
                    f"{name}: histogram explicit buckets must be strictly "
                    f"increasing positive numbers, got {buckets!r}",
                )
            )


def validate(config: dict) -> list[Finding]:
    """Return findings for a parsed Collector config dict."""
    findings: list[Finding] = []
    if not isinstance(config, dict):
        return [
            Finding(
                "error", "config-not-a-mapping", "collector config is not a mapping"
            )
        ]
    connectors = config.get("connectors") or {}
    spanmetrics = {n: c for n, c in connectors.items() if _is_spanmetrics(n)}
    if not spanmetrics:
        return [
            Finding(
                "warning",
                "no-spanmetrics-connector",
                "no spanmetrics connector defined",
            )
        ]
    for name, connector in sorted(spanmetrics.items()):
        _check_connector(name, connector, findings)

    pipelines = (config.get("service") or {}).get("pipelines") or {}
    traces_using: dict[str, list[tuple[str, dict]]] = {n: [] for n in spanmetrics}
    metrics_using: dict[str, list[str]] = {n: [] for n in spanmetrics}
    for pipe_name, pipe in sorted(pipelines.items()):
        if not isinstance(pipe, dict):
            continue
        kind = pipe_name.split("/", 1)[0]
        for exporter in pipe.get("exporters") or []:
            if kind == "traces" and exporter in traces_using:
                traces_using[exporter].append((pipe_name, pipe))
        for receiver in pipe.get("receivers") or []:
            if kind == "metrics" and receiver in metrics_using:
                metrics_using[receiver].append(pipe_name)

    for name, connector in sorted(spanmetrics.items()):
        if not traces_using[name]:
            findings.append(
                Finding(
                    "error",
                    "connector-not-fed",
                    f"{name}: not an exporter of any traces pipeline",
                )
            )
        if not metrics_using[name]:
            findings.append(
                Finding(
                    "error",
                    "connector-not-drained",
                    f"{name}: not a receiver of any metrics pipeline",
                )
            )
        if isinstance(connector, dict) and connector.get("self_time"):
            for pipe_name, pipe in traces_using[name]:
                processors = pipe.get("processors") or []
                if not any(_is_groupbytrace(p) for p in processors):
                    findings.append(
                        Finding(
                            "error",
                            "self-time-without-groupbytrace",
                            f"{name}: self_time is true but traces pipeline "
                            f"{pipe_name!r} has no groupbytrace processor "
                            "upstream, so traces arrive incomplete and "
                            "self-time is wrong",
                        )
                    )
    return findings


def errors(findings: list[Finding]) -> list[Finding]:
    return [f for f in findings if f.severity == "error"]


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print(
            "usage: otel_spanmetrics_cardinality_lint.py CONFIG.json", file=sys.stderr
        )
        return 2
    with open(argv[1], encoding="utf-8") as fh:
        config = json.load(fh)
    findings = validate(config)
    for finding in findings:
        print(f"{finding.severity}: [{finding.code}] {finding.message}")
    return 1 if errors(findings) else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
