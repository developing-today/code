#!/usr/bin/env python3
"""OTel Collector healthcheck v2 migration checker (#27163).

Pure core: validates a collector config mapping (already parsed from YAML)
against the healthcheckv2extension model:
- deprecated ``check_collector_pipeline`` settings must be gone;
- ``extension.healthcheck.useComponentStatus`` feature gate must be enabled;
- liveness vs readiness probe mappings must be explicit: recoverable
  component errors fail readiness only (process stays alive), permanent
  errors fail liveness (restart is the remedy).
"""

from __future__ import annotations

FEATURE_GATE = "extension.healthcheck.useComponentStatus"
DEPRECATED_KEYS = ("check_collector_pipeline",)


def _walk(obj, path=""):
    if isinstance(obj, dict):
        for k, v in obj.items():
            yield f"{path}.{k}" if path else str(k), v
            yield from _walk(v, f"{path}.{k}" if path else str(k))
    elif isinstance(obj, list):
        for i, v in enumerate(obj):
            yield from _walk(v, f"{path}[{i}]")


def check_config(config: dict, feature_gates: list[str]) -> list[str]:
    """Return a list of migration violations (empty = migrated)."""
    problems: list[str] = []
    for path, _ in _walk(config):
        leaf = path.rsplit(".", 1)[-1]
        if leaf in DEPRECATED_KEYS:
            problems.append(f"deprecated {leaf} still present at {path}")
    enabled = {g.lstrip("+") for g in feature_gates if g.startswith("+")}
    disabled = {g.lstrip("-") for g in feature_gates if g.startswith("-")}
    if FEATURE_GATE in disabled:
        problems.append(f"feature gate {FEATURE_GATE} explicitly disabled")
    elif FEATURE_GATE not in enabled:
        problems.append(f"feature gate +{FEATURE_GATE} not enabled")
    ext = (config.get("extensions") or {}).get("healthcheck")
    if ext is None:
        problems.append("extensions.healthcheck not configured")
        return problems
    probes = ext.get("probes") or {}
    for name in ("liveness", "readiness"):
        if name not in probes:
            problems.append(f"probes.{name} mapping not defined")
    return problems


def probe_outcome(component_status: str, error_kind: str | None) -> dict:
    """Map component status to probe results.

    Recoverable errors: readiness fails, liveness passes (no restart loop).
    Permanent errors: both fail (restart required).
    """
    if component_status == "ok":
        return {"liveness": True, "readiness": True}
    if error_kind == "recoverable":
        return {"liveness": True, "readiness": False}
    if error_kind == "permanent":
        return {"liveness": False, "readiness": False}
    raise ValueError(f"unknown error_kind: {error_kind!r}")


def aggregate(statuses: list[tuple[str, str | None]]) -> dict:
    """Worst-of aggregation across components."""
    live = ready = True
    for status, kind in statuses:
        out = probe_outcome(status, kind)
        live = live and out["liveness"]
        ready = ready and out["readiness"]
    return {"liveness": live, "readiness": ready}


if __name__ == "__main__":
    good = {
        "extensions": {
            "healthcheck": {
                "probes": {
                    "liveness": {"path": "/live"},
                    "readiness": {"path": "/ready"},
                }
            }
        }
    }
    assert check_config(good, [f"+{FEATURE_GATE}"]) == []
    print("otel_healthcheck_v2 ok")
