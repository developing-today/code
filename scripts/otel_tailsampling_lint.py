#!/usr/bin/env python3
"""OTel Collector tail_sampling placement lint (#25646).

tail_sampling reassembles spans by trace ID and forwards them on a
fresh context: processors that read connection context (k8sattributes
above all) must run BEFORE it, or the context is already lost.
tail_storage only takes effect behind the
processor.tailsamplingprocessor.tailstorageextension feature gate.
And with more than one collector replica, spans of one trace must be
routed to a single tail-sampling tier (loadbalancing exporter keyed
by trace ID) or sampling decisions fragment across replicas.
"""

from __future__ import annotations

TAIL = "tail_sampling"
CONTEXT_PROCESSORS = {"k8sattributes"}
FEATURE_GATE = "processor.tailsamplingprocessor.tailstorageextension"


def _base(name: str) -> str:
    return name.split("/", 1)[0]


def audit_pipeline(processors: list, config: dict | None = None) -> list[str]:
    """Findings for one traces pipeline.  config may carry
    tail_storage (bool/str), feature_gates (list), replicas (int),
    exporters (list of exporter names on the sending tier)."""
    config = config or {}
    names = [_base(p) for p in processors]
    findings = []
    if TAIL in names:
        tail_at = names.index(TAIL)
        for proc in names[tail_at + 1 :]:
            if proc in CONTEXT_PROCESSORS:
                findings.append(
                    f"{proc} runs after tail_sampling; connection "
                    "context is lost when spans are reassembled -- "
                    "move it before tail_sampling"
                )
        if names.count(TAIL) > 1:
            findings.append("tail_sampling appears more than once in one pipeline")
    if config.get("tail_storage"):
        gates = config.get("feature_gates") or []
        if FEATURE_GATE not in gates:
            findings.append(
                "tail_storage is set without the "
                f"{FEATURE_GATE} feature gate; it will be ignored"
            )
    replicas = config.get("replicas") or 1
    if TAIL in names and replicas > 1:
        exporters = [_base(e) for e in config.get("exporters") or []]
        if "loadbalancing" not in exporters:
            findings.append(
                f"tail_sampling with {replicas} replicas but no "
                "loadbalancing (trace-ID routing) tier in front; "
                "one trace's spans must reach one sampler"
            )
    return findings


def audit_decision_wait(seconds) -> list[str]:
    """decision_wait must be positive and bounded: too small samples
    incomplete traces, unbounded holds memory without limit."""
    if not isinstance(seconds, (int, float)) or isinstance(seconds, bool):
        return ["decision_wait is not a number of seconds"]
    if seconds <= 0:
        return ["decision_wait must be positive"]
    if seconds > 600:
        return [
            f"decision_wait {seconds}s exceeds the 600s bound; "
            "held traces grow collector memory"
        ]
    return []


def _self_check() -> None:
    assert audit_pipeline(["k8sattributes", "tail_sampling", "batch"]) == []
    assert audit_pipeline(["tail_sampling", "k8sattributes"])
    assert audit_pipeline(["tail_sampling"], {"tail_storage": "file"})
    assert (
        audit_pipeline(
            ["tail_sampling"], {"tail_storage": "file", "feature_gates": [FEATURE_GATE]}
        )
        == []
    )
    assert audit_pipeline(["tail_sampling"], {"replicas": 3})
    assert (
        audit_pipeline(
            ["tail_sampling"], {"replicas": 3, "exporters": ["loadbalancing"]}
        )
        == []
    )
    assert audit_decision_wait(30) == []
    assert audit_decision_wait(0)
    print("otel_tailsampling_lint self-check ok")


if __name__ == "__main__":
    _self_check()
