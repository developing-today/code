#!/usr/bin/env python3
"""OTel groupbytraceprocessor tuning + eviction alert guard.

Issue #25895: groupbytrace buffers spans per trace until wait_duration
elapses or num_traces is reached; traces evicted before completion
(otelcol_processor_groupbytrace_traces_evicted) silently break tail
sampling decisions downstream. This guard checks the processor config
(explicit wait_duration / num_traces, sane bounds, emit mode chosen
deliberately against downstream tail sampling), evaluates live alert
thresholds (any eviction is critical; queue depth near capacity is a
warning before evictions start), and recommends an emit mode from the
observed services-per-trace shape.
"""

from __future__ import annotations

import re

EMIT_MODES = {"first_event", "service", "trace"}
# Below this, traces flush before slow spans arrive; above it, decision
# latency and buffered memory grow without completeness gains.
WAIT_MIN_S = 1.0
WAIT_MAX_S = 120.0
# Rough per-trace buffered-span footprint used only for the memory
# headroom estimate, not as a hard limit.
BYTES_PER_TRACE_ESTIMATE = 64 * 1024
QUEUE_WARN_RATIO = 0.8

_DURATION = re.compile(r"^(\d+(?:\.\d+)?)(ms|s|m|h)$")
_UNIT_S = {"ms": 0.001, "s": 1.0, "m": 60.0, "h": 3600.0}


def parse_duration(value) -> float | None:
    """Seconds for a Go-style duration string/number, else None."""
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        return float(value)
    if not isinstance(value, str):
        return None
    match = _DURATION.match(value.strip())
    if not match:
        return None
    return float(match.group(1)) * _UNIT_S[match.group(2)]


def _groupbytrace_processors(config: dict) -> dict:
    processors = config.get("processors") or {}
    return {
        name: (proc or {})
        for name, proc in processors.items()
        if name.split("/")[0] == "groupbytrace"
    }


def check_config(
    config: dict,
    *,
    tail_sampling_downstream: bool = False,
    memory_limit_bytes: int | None = None,
) -> dict:
    findings: list[str] = []
    found = _groupbytrace_processors(config)
    if not found:
        findings.append(
            "no groupbytrace processor configured; traces reach tail sampling ungrouped"
        )
    for name, proc in found.items():
        wait = parse_duration(proc.get("wait_duration"))
        if wait is None:
            findings.append(
                f"{name}: wait_duration missing or unparseable; "
                "set it explicitly (default hides flush latency)"
            )
        elif wait < WAIT_MIN_S:
            findings.append(
                f"{name}: wait_duration {wait:g}s below "
                f"{WAIT_MIN_S:g}s floor; slow spans arrive after "
                "the trace already flushed"
            )
        elif wait > WAIT_MAX_S:
            findings.append(
                f"{name}: wait_duration {wait:g}s above "
                f"{WAIT_MAX_S:g}s ceiling; decision latency and "
                "buffered memory grow without completeness gain"
            )
        num_traces = proc.get("num_traces")
        if (
            not isinstance(num_traces, int)
            or isinstance(num_traces, bool)
            or num_traces <= 0
        ):
            findings.append(
                f"{name}: num_traces missing or not a positive "
                "integer; the buffer bound must be explicit or "
                "evictions are unbounded"
            )
        elif memory_limit_bytes:
            estimate = num_traces * BYTES_PER_TRACE_ESTIMATE
            if estimate > memory_limit_bytes // 2:
                findings.append(
                    f"{name}: num_traces {num_traces} estimates "
                    f"{estimate} buffered bytes, over half the "
                    f"{memory_limit_bytes}-byte memory limit"
                )
        emit = proc.get("emit_mode") or proc.get("emit_strategy")
        if emit is None:
            findings.append(
                f"{name}: emit_mode unset; choose service vs "
                "trace deliberately (memory vs completeness)"
            )
        elif emit not in EMIT_MODES:
            findings.append(
                f"{name}: emit_mode {emit!r} not one of {sorted(EMIT_MODES)}"
            )
        elif tail_sampling_downstream and emit == "service":
            findings.append(
                f"{name}: emit_mode service with tail sampling "
                "downstream; per-service fragments reach the "
                "sampler before the trace is complete"
            )
    return {"ok": not findings, "findings": findings}


def alert_state(
    traces_evicted: float, queue_depth: float, queue_capacity: float
) -> dict:
    """Alert thresholds: any eviction critical, deep queue warning."""
    if queue_capacity <= 0:
        return {
            "level": "critical",
            "reasons": [
                "queue capacity unknown; depth ratio "
                "unmeasurable, evictions cannot be forecast"
            ],
        }
    reasons: list[str] = []
    level = "ok"
    if traces_evicted > 0:
        level = "critical"
        reasons.append(
            f"traces_evicted={traces_evicted:g} > 0; raise "
            "num_traces or shorten wait_duration before tail "
            "sampling decisions degrade"
        )
    ratio = queue_depth / queue_capacity
    if ratio >= QUEUE_WARN_RATIO:
        if level == "ok":
            level = "warning"
        reasons.append(
            f"queue depth ratio {ratio:.2f} >= {QUEUE_WARN_RATIO}; evictions imminent"
        )
    return {"level": level, "reasons": reasons}


def recommend_emit_mode(
    services_per_trace: float, *, tail_sampling_downstream: bool = False
) -> str:
    """trace when completeness matters or traces are single-service."""
    if tail_sampling_downstream or services_per_trace <= 1.5:
        return "trace"
    return "service"


if __name__ == "__main__":
    good = {
        "processors": {
            "groupbytrace": {
                "wait_duration": "10s",
                "num_traces": 10000,
                "emit_mode": "trace",
            }
        }
    }
    assert check_config(good, tail_sampling_downstream=True)["ok"]
    assert alert_state(0, 10, 100)["level"] == "ok"
    assert alert_state(1, 10, 100)["level"] == "critical"
    print("otel_groupbytrace_guard self-check ok")
