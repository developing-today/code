#!/usr/bin/env python3
"""Jaeger v2 deployment template: v1 env-vars -> OTel Collector YAML (#25272).

Jaeger v2 is an OpenTelemetry Collector distribution: the v1 all-in-one /
collector / query binaries and their env-var flags are gone, replaced by one
collector YAML with receivers/processors/exporters/extensions and
${env:VAR} interpolation. Collector (ingest) and query (read) scale
independently by running the same binary with different pipelines/ports.
This module renders that template, maps common v1 env vars to v2 YAML, and
validates a rendered config dict before it ships.
"""

from __future__ import annotations

# v1 env var -> (v2 YAML path, note). None path = removed in v2.
V1_TO_V2 = {
    "SPAN_STORAGE_TYPE": (
        "exporters.jaeger_storage_exporter.trace_storage",
        "storage backend now named in jaeger_storage extension",
    ),
    "ES_SERVER_URLS": (
        "extensions.jaeger_storage.backends.primary.elasticsearch.server_urls",
        "use ${env:ES_SERVER_URLS} interpolation",
    ),
    "CASSANDRA_SERVERS": (
        "extensions.jaeger_storage.backends.primary.cassandra.servers",
        "",
    ),
    "COLLECTOR_OTLP_ENABLED": (
        None,
        "OTLP receiver is always available in v2; enable by listing it in a pipeline",
    ),
    "COLLECTOR_ZIPKIN_HOST_PORT": ("receivers.zipkin.endpoint", "default :9411"),
    "QUERY_BASE_PATH": ("extensions.jaeger_query.base_path", ""),
    "QUERY_STATIC_FILES": (
        "extensions.jaeger_query.ui.config_file",
        "UI config file, not a dir",
    ),
    "METRICS_STORAGE_TYPE": (
        "extensions.jaeger_query.metrics_storage",
        "prometheus only in v2",
    ),
    "PROMETHEUS_SERVER_URL": (
        "extensions.jaeger_query.metrics_storage.prometheus.server_url",
        "",
    ),
    "SAMPLING_STRATEGIES_FILE": (
        "extensions.remote_sampling.file",
        "remote_sampling extension",
    ),
    "COLLECTOR_QUEUE_SIZE": (
        "processors.batch.send_batch_size",
        "batch processor replaces the v1 in-memory queue sizing",
    ),
    "LOG_LEVEL": ("service.telemetry.logs.level", ""),
}


def render_template(storage: str = "elasticsearch") -> dict:
    """Collector + query deployments with independent scaling knobs."""
    if storage not in ("elasticsearch", "cassandra", "badger", "memory"):
        raise ValueError(f"unsupported jaeger v2 storage backend: {storage!r}")
    backend = {
        storage: {"server_urls": ["${env:ES_SERVER_URLS}"]}
        if storage == "elasticsearch"
        else {}
    }
    return {
        "extensions": {
            "jaeger_storage": {"backends": {"primary": backend}},
            "jaeger_query": {
                "storage": {"traces": "primary"},
                "base_path": "${env:QUERY_BASE_PATH:-/}",
            },
            "health_check": {"endpoint": "0.0.0.0:13133"},
        },
        "receivers": {
            "otlp": {
                "protocols": {
                    "grpc": {"endpoint": "0.0.0.0:4317"},
                    "http": {"endpoint": "0.0.0.0:4318"},
                }
            }
        },
        "processors": {"batch": {"send_batch_size": 8192, "timeout": "5s"}},
        "exporters": {"jaeger_storage_exporter": {"trace_storage": "primary"}},
        "service": {
            "extensions": ["jaeger_storage", "jaeger_query", "health_check"],
            "telemetry": {"logs": {"level": "${env:LOG_LEVEL:-info}"}},
            "pipelines": {
                "traces": {
                    "receivers": ["otlp"],
                    "processors": ["batch"],
                    "exporters": ["jaeger_storage_exporter"],
                }
            },
        },
        # Split scaling: ingest and read scale on different signals.
        "deployments": {
            "collector": {
                "replicas": 3,
                "resources": {"cpu": "1", "memory": "2Gi"},
                "ports": [4317, 4318],
                "autoscale_on": "ingest_spans_per_sec",
            },
            "query": {
                "replicas": 2,
                "resources": {"cpu": "500m", "memory": "1Gi"},
                "ports": [16686],
                "autoscale_on": "query_requests_per_sec",
            },
        },
    }


def migrate_env(env: dict) -> dict:
    """Map a v1 env dict to v2 YAML paths; unknown/removed vars are findings."""
    mapped, findings = {}, []
    for key, value in sorted(env.items()):
        if key not in V1_TO_V2:
            findings.append(f"{key}: no v2 equivalent known — drop or map by hand")
            continue
        path, note = V1_TO_V2[key]
        if path is None:
            findings.append(f"{key}: removed in v2 ({note})")
        else:
            mapped[path] = value
    return {"yaml_values": mapped, "findings": findings}


def validate_template(cfg: dict) -> list[str]:
    out = []
    svc = cfg.get("service", {})
    for name in svc.get("extensions", []):
        if name not in cfg.get("extensions", {}):
            out.append(f"service.extensions lists undefined extension {name!r}")
    for pipe, spec in svc.get("pipelines", {}).items():
        for kind in ("receivers", "processors", "exporters"):
            for comp in spec.get(kind, []):
                if comp not in cfg.get(kind, {}):
                    out.append(f"pipeline {pipe}: undefined {kind[:-1]} {comp!r}")
    deps = cfg.get("deployments", {})
    if set(deps) < {"collector", "query"}:
        out.append("collector and query must be separate deployments (split scaling)")
    elif deps["collector"].get("replicas") == deps["query"].get("replicas") and deps[
        "collector"
    ].get("resources") == deps["query"].get("resources"):
        out.append(
            "collector/query scaling identical: split scaling not actually configured"
        )
    text = repr(cfg)
    if "SPAN_STORAGE_TYPE" in text or "COLLECTOR_OTLP_ENABLED" in text:
        out.append("v1 env var leaked into v2 YAML")
    return out


def _self_check() -> None:
    cfg = render_template()
    assert validate_template(cfg) == [], validate_template(cfg)
    m = migrate_env(
        {
            "ES_SERVER_URLS": "http://es:9200",
            "COLLECTOR_OTLP_ENABLED": "true",
            "WHATEVER": "x",
        }
    )
    assert m["yaml_values"] and len(m["findings"]) == 2, m
    print("jaeger_v2_template self-check ok")


if __name__ == "__main__":
    _self_check()
