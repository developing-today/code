#!/usr/bin/env python3
"""OpenTelemetry Collector nop exporter production guardrail (#27419).

The `nop` exporter discards everything it receives. It is a legitimate
placeholder in benchmarks and pipeline-shape tests, but in production a
pipeline whose sole exporter is `nop` silently drops all telemetry.

Rules enforced here, over an already-parsed Collector config (dict):
- A referenced `nop` exporter is serialized explicitly as `nop: {}`
  in generated configs, never omitted and never with settings (the
  exporter takes no configuration; unknown fields fail Collector
  startup, so carrying them is an error here first).
- A non-benchmark pipeline whose only exporter is `nop` (or a named
  `nop/<id>` instance) produces a warning naming the pipeline.
- Pipelines referencing undefined exporters are errors, as is a
  pipeline with no exporters at all.
"""

from __future__ import annotations

import json
import sys


def _is_nop(exporter_name):
    return exporter_name == "nop" or exporter_name.startswith("nop/")


def serialize_exporters(exporters):
    """Return the exporters mapping with every nop instance explicit.

    Generated configs must carry `nop: {}` rather than dropping the
    key, so a reader can tell the placeholder was deliberate.
    """
    rendered = {}
    for name, settings in (exporters or {}).items():
        if _is_nop(name):
            rendered[name] = {}
        else:
            rendered[name] = settings if settings is not None else {}
    return rendered


def validate_config(config, benchmark=False):
    """Return findings: list of {level, pipeline, message} dicts."""
    findings = []

    def add(level, pipeline, message):
        findings.append(
            {"level": level, "pipeline": pipeline, "message": message}
        )

    if not isinstance(config, dict):
        add("error", None, "collector config must be a mapping")
        return findings

    exporters = config.get("exporters") or {}
    if not isinstance(exporters, dict):
        add("error", None, "exporters must be a mapping")
        exporters = {}

    for name, settings in exporters.items():
        if _is_nop(name) and settings:
            add(
                "error",
                None,
                "exporter {!r} takes no configuration; serialize it "
                "explicitly as `{}: {{}}`".format(name, name),
            )

    service = config.get("service") or {}
    pipelines = service.get("pipelines") or {}
    if not isinstance(pipelines, dict):
        add("error", None, "service.pipelines must be a mapping")
        return findings

    for pipeline_name, pipeline in pipelines.items():
        pipeline = pipeline or {}
        names = pipeline.get("exporters") or []
        if not names:
            add(
                "error",
                pipeline_name,
                "pipeline has no exporters; telemetry has nowhere to go",
            )
            continue
        for name in names:
            if name not in exporters:
                add(
                    "error",
                    pipeline_name,
                    "pipeline references undefined exporter {!r}".format(name),
                )
        if all(_is_nop(name) for name in names) and not benchmark:
            add(
                "warning",
                pipeline_name,
                "sole exporter is nop: this pipeline discards all "
                "telemetry in production (pass benchmark=True only for "
                "benchmark/test configs)",
            )
    return findings


def main(argv):
    benchmark = "--benchmark" in argv[1:]
    paths = [a for a in argv[1:] if not a.startswith("--")]
    if len(paths) != 1:
        print("usage: otel_nop_exporter_guard.py [--benchmark] CONFIG.json")
        return 2
    with open(paths[0], encoding="utf-8") as handle:
        config = json.load(handle)
    findings = validate_config(config, benchmark=benchmark)
    for finding in findings:
        where = finding["pipeline"] or "-"
        print("{} {}: {}".format(finding["level"].upper(), where,
                                 finding["message"]))
    if not findings:
        print("ok: no nop exporter findings")
    return 1 if any(f["level"] == "error" for f in findings) else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
