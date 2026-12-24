#!/usr/bin/env python3
"""Isolated OTLP Profiles pipeline + frame-pointer overhead gate (#24668).

#24668 prototypes continuous profiling: an isolated OpenTelemetry
Collector pipeline receiving Alpha OTLP Profiles correlated by
Resource and trace_id/span_id, plus a measured go/no-go on
``-C force-frame-pointers=yes`` for release builds. The prototype
must never share the production telemetry path, so this checker
validates a collector config (as a parsed dict) for:

- a dedicated ``profiles`` pipeline whose receivers/exporters are not
  shared with the traces/metrics/logs pipelines (isolation);
- a profiles receiver endpoint distinct from the production OTLP
  endpoint (4317/4318), so profile traffic cannot land on the
  production collector by accident;
- ``memory_limiter`` + ``batch`` processors (profiles are large;
  an unbounded pipeline is a memory incident waiting for a spike);
- correlation requirements declared: Resource ``service.name``
  required, and span correlation (trace_id/span_id) enabled, so a
  sample profile can be linked to its trace.

It also judges the frame-pointer experiment: given paired baseline /
force-frame-pointers measurements (build seconds and a runtime
benchmark), overhead is computed per axis and the recommendation is
``go`` only when runtime overhead is within budget and build-time
overhead is within its (looser) budget. Missing or non-positive
measurements are refused, never treated as zero overhead.
"""

PROD_OTLP_PORTS = (4317, 4318)
DEFAULT_RUNTIME_BUDGET_PCT = 3.0
DEFAULT_BUILD_BUDGET_PCT = 10.0


def _pipelines(config):
    service = config.get("service") or {}
    return service.get("pipelines") or {}


def _endpoint_port(endpoint):
    if not isinstance(endpoint, str) or ":" not in endpoint:
        return None
    tail = endpoint.rsplit(":", 1)[1].strip()
    return int(tail) if tail.isdigit() else None


def validate_pipeline(config):
    """Return findings for a collector config dict; [] means isolated."""
    findings = []
    pipelines = _pipelines(config)
    profiles = pipelines.get("profiles")
    if not isinstance(profiles, dict):
        return ["no service.pipelines.profiles pipeline declared"]
    receivers = config.get("receivers") or {}
    exporters = config.get("exporters") or {}

    prof_receivers = set(profiles.get("receivers") or [])
    prof_exporters = set(profiles.get("exporters") or [])
    if not prof_receivers:
        findings.append("profiles pipeline declares no receivers")
    if not prof_exporters:
        findings.append("profiles pipeline declares no exporters")

    for name, pipe in pipelines.items():
        if name == "profiles" or not isinstance(pipe, dict):
            continue
        shared_r = prof_receivers & set(pipe.get("receivers") or [])
        shared_e = prof_exporters & set(pipe.get("exporters") or [])
        if shared_r:
            findings.append(
                f"profiles pipeline shares receiver(s) {sorted(shared_r)} "
                f"with {name} pipeline: not isolated"
            )
        if shared_e:
            findings.append(
                f"profiles pipeline shares exporter(s) {sorted(shared_e)} "
                f"with {name} pipeline: not isolated"
            )

    for name in sorted(prof_receivers):
        receiver = receivers.get(name) or {}
        protocols = receiver.get("protocols") or {}
        endpoints = []
        for proto in protocols.values():
            if isinstance(proto, dict) and proto.get("endpoint"):
                endpoints.append(proto["endpoint"])
        if receiver.get("endpoint"):
            endpoints.append(receiver["endpoint"])
        if not endpoints:
            findings.append(f"profiles receiver {name} declares no endpoint")
        for endpoint in endpoints:
            port = _endpoint_port(endpoint)
            if port in PROD_OTLP_PORTS:
                findings.append(
                    f"profiles receiver {name} endpoint {endpoint} uses "
                    f"production OTLP port {port}: profiles must land on "
                    "a separate collector/endpoint"
                )

    processors = list(profiles.get("processors") or [])
    for required in ("memory_limiter", "batch"):
        if not any(p == required or p.startswith(required + "/") for p in processors):
            findings.append(f"profiles pipeline missing {required} processor")

    correlation = profiles.get("correlation") or {}
    resource_keys = correlation.get("resource_keys") or []
    if "service.name" not in resource_keys:
        findings.append("profiles correlation must require Resource service.name")
    if not correlation.get("span_correlation"):
        findings.append(
            "profiles correlation must enable trace_id/span_id span "
            "correlation so a profile links to its trace"
        )
    return findings


def overhead_verdict(
    baseline,
    candidate,
    runtime_budget_pct=DEFAULT_RUNTIME_BUDGET_PCT,
    build_budget_pct=DEFAULT_BUILD_BUDGET_PCT,
):
    """Judge paired measurements; refuse missing/non-positive numbers."""
    verdict = {
        "go": False,
        "runtime_overhead_pct": None,
        "build_overhead_pct": None,
        "reason": "",
    }
    for label, pair in (("baseline", baseline), ("candidate", candidate)):
        for axis in ("build_seconds", "runtime_seconds"):
            value = (pair or {}).get(axis)
            if not isinstance(value, (int, float)) or value <= 0:
                verdict["reason"] = (
                    f"{label} {axis} missing or non-positive: "
                    "overhead unmeasured, no-go by default"
                )
                return verdict
    runtime = (candidate["runtime_seconds"] / baseline["runtime_seconds"] - 1.0) * 100.0
    build = (candidate["build_seconds"] / baseline["build_seconds"] - 1.0) * 100.0
    verdict["runtime_overhead_pct"] = round(runtime, 3)
    verdict["build_overhead_pct"] = round(build, 3)
    if runtime > runtime_budget_pct:
        verdict["reason"] = (
            f"runtime overhead {runtime:.2f}% exceeds {runtime_budget_pct}% budget"
        )
    elif build > build_budget_pct:
        verdict["reason"] = (
            f"build-time overhead {build:.2f}% exceeds {build_budget_pct}% budget"
        )
    else:
        verdict["go"] = True
        verdict["reason"] = (
            f"runtime {runtime:+.2f}% and build {build:+.2f}% within "
            "budget: force-frame-pointers acceptable for profiling"
        )
    return verdict


GOOD_CONFIG = {
    "receivers": {
        "otlp": {"protocols": {"grpc": {"endpoint": "0.0.0.0:4317"}}},
        "otlp/profiles": {"protocols": {"grpc": {"endpoint": "0.0.0.0:14317"}}},
    },
    "exporters": {"otlp/prod": {}, "otlp/profiles": {}},
    "service": {
        "pipelines": {
            "traces": {
                "receivers": ["otlp"],
                "processors": ["batch"],
                "exporters": ["otlp/prod"],
            },
            "profiles": {
                "receivers": ["otlp/profiles"],
                "processors": ["memory_limiter", "batch"],
                "exporters": ["otlp/profiles"],
                "correlation": {
                    "resource_keys": ["service.name"],
                    "span_correlation": True,
                },
            },
        }
    },
}


def _self_check() -> None:
    assert validate_pipeline(GOOD_CONFIG) == []
    assert validate_pipeline({})
    shared = {
        "service": {
            "pipelines": {
                "traces": {"receivers": ["otlp"], "exporters": ["x"]},
                "profiles": {
                    "receivers": ["otlp"],
                    "exporters": ["x"],
                    "processors": ["memory_limiter", "batch"],
                    "correlation": {
                        "resource_keys": ["service.name"],
                        "span_correlation": True,
                    },
                },
            }
        },
        "receivers": {"otlp": {"endpoint": "0.0.0.0:4317"}},
    }
    findings = validate_pipeline(shared)
    assert any("not isolated" in f for f in findings), findings
    assert any("production OTLP port" in f for f in findings), findings
    go = overhead_verdict(
        {"build_seconds": 100, "runtime_seconds": 50},
        {"build_seconds": 105, "runtime_seconds": 51},
    )
    assert go["go"], go
    assert not overhead_verdict(
        {"build_seconds": 100, "runtime_seconds": 50},
        {"build_seconds": 101, "runtime_seconds": 60},
    )["go"]
    assert not overhead_verdict({}, {"build_seconds": 1, "runtime_seconds": 1})["go"]
    print("otlp_profiles_pipeline_check self-check ok")


if __name__ == "__main__":
    _self_check()
