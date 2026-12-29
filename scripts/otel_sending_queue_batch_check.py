#!/usr/bin/env python3
"""OTel Collector sending_queue batching migration check (#26511).

Static validator (stdlib only; caller parses YAML/JSON into dicts) for
the exporterhelper batching migration:

- A pipeline must not stack both batching layers: the legacy
  ``batch`` processor *and* exporter ``sending_queue.batch``.  Two
  batchers in series double the latency budget and make flush
  behaviour nobody's model.
- Exporter batching must be bounded: ``sending_queue.batch.max_size``
  present and positive, ``min_size <= max_size``, and a positive
  ``flush_timeout``.  The legacy spelling is checked too --
  ``send_batch_size`` without a positive ``send_batch_max_size`` is
  the unbounded-batch warning this issue names.
- An enabled ``sending_queue`` needs a bounded ``queue_size`` and at
  least one consumer; ``enabled: false`` with batch settings left
  behind is reported as dead config.

Source supplement: research-supplement-otel-batchprocessor-queue-batch-21513-b240-v1
Refs #21513, #18437, #20785.
"""

from __future__ import annotations

import re
import sys
from dataclasses import dataclass

_DURATION = re.compile(r"^(\d+(?:\.\d+)?)(ms|s|m|h)$")
_DURATION_SECONDS = {"ms": 0.001, "s": 1.0, "m": 60.0, "h": 3600.0}


@dataclass(frozen=True)
class Finding:
    severity: str  # "error" | "warning"
    code: str
    message: str


def _is_batch_processor(name: str) -> bool:
    return name == "batch" or name.startswith("batch/")


def _positive_int(value: object) -> bool:
    return isinstance(value, int) and not isinstance(value, bool) and value > 0


def _duration_seconds(value: object) -> float | None:
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        return float(value)
    if isinstance(value, str):
        match = _DURATION.match(value.strip())
        if match:
            return float(match.group(1)) * _DURATION_SECONDS[match.group(2)]
    return None


def _exporter_batches(exporter: dict) -> bool:
    queue = exporter.get("sending_queue") or {}
    return bool(queue.get("enabled")) and isinstance(queue.get("batch"), dict)


def _check_exporter(name: str, exporter: dict, findings: list[Finding]) -> None:
    if not isinstance(exporter, dict):
        findings.append(
            Finding(
                "error", "exporter-not-a-mapping", f"exporter {name!r} is not a mapping"
            )
        )
        return
    if "send_batch_size" in exporter and not _positive_int(
        exporter.get("send_batch_max_size")
    ):
        findings.append(
            Finding(
                "warning",
                "send-batch-max-unbounded",
                f"exporter {name!r} sets send_batch_size with no positive "
                "send_batch_max_size; batches are unbounded",
            )
        )
    queue = exporter.get("sending_queue")
    if queue is None:
        return
    if not isinstance(queue, dict):
        findings.append(
            Finding(
                "error",
                "sending-queue-not-a-mapping",
                f"exporter {name!r} sending_queue is not a mapping",
            )
        )
        return
    if not queue.get("enabled"):
        if queue.get("batch") is not None:
            findings.append(
                Finding(
                    "warning",
                    "batch-on-disabled-queue",
                    f"exporter {name!r} configures sending_queue.batch "
                    "while the queue is disabled; dead config",
                )
            )
        return
    if not _positive_int(queue.get("queue_size")):
        findings.append(
            Finding(
                "error",
                "queue-size-unbounded",
                f"exporter {name!r} sending_queue needs a positive queue_size",
            )
        )
    consumers = queue.get("num_consumers", 1)
    if not _positive_int(consumers):
        findings.append(
            Finding(
                "error",
                "num-consumers",
                f"exporter {name!r} num_consumers {consumers!r} must be at least 1",
            )
        )
    batch = queue.get("batch")
    if batch is None:
        return
    if not isinstance(batch, dict):
        findings.append(
            Finding(
                "error",
                "batch-not-a-mapping",
                f"exporter {name!r} sending_queue.batch is not a mapping",
            )
        )
        return
    max_size = batch.get("max_size")
    if not _positive_int(max_size):
        findings.append(
            Finding(
                "warning",
                "batch-max-unbounded",
                f"exporter {name!r} sending_queue.batch has no positive "
                "max_size; batches are unbounded",
            )
        )
    min_size = batch.get("min_size")
    if min_size is not None:
        if not _positive_int(min_size):
            findings.append(
                Finding(
                    "error",
                    "batch-min-size",
                    f"exporter {name!r} batch min_size {min_size!r} must be positive",
                )
            )
        elif _positive_int(max_size) and min_size > max_size:
            findings.append(
                Finding(
                    "error",
                    "batch-min-exceeds-max",
                    f"exporter {name!r} batch min_size {min_size} exceeds "
                    f"max_size {max_size}; the min can never be reached",
                )
            )
    flush = batch.get("flush_timeout")
    if flush is not None:
        seconds = _duration_seconds(flush)
        if seconds is None or seconds <= 0:
            findings.append(
                Finding(
                    "error",
                    "flush-timeout",
                    f"exporter {name!r} batch flush_timeout {flush!r} "
                    "must be a positive duration",
                )
            )


def validate(config: dict) -> list[Finding]:
    findings: list[Finding] = []
    if not isinstance(config, dict):
        return [Finding("error", "not-a-mapping", "config must be a mapping")]
    exporters = config.get("exporters") or {}
    for name, exporter in exporters.items():
        _check_exporter(name, exporter, findings)
    pipelines = (config.get("service") or {}).get("pipelines") or {}
    for pipe_name, pipeline in pipelines.items():
        if not isinstance(pipeline, dict):
            continue
        processors = pipeline.get("processors") or []
        if not any(_is_batch_processor(str(p)) for p in processors):
            continue
        for exporter_name in pipeline.get("exporters") or []:
            exporter = exporters.get(exporter_name) or {}
            if isinstance(exporter, dict) and _exporter_batches(exporter):
                findings.append(
                    Finding(
                        "error",
                        "double-batching",
                        f"pipeline {pipe_name!r} stacks the batch processor "
                        f"and exporter {exporter_name!r} sending_queue "
                        "batching; keep exactly one batching layer",
                    )
                )
    return findings


def errors(findings: list[Finding]) -> list[Finding]:
    return [f for f in findings if f.severity == "error"]


def main(argv: list[str]) -> int:
    print(
        "otel-sending-queue-batch-check: import validate; see module docstring (#26511)"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
