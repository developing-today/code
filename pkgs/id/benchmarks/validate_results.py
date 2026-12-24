#!/usr/bin/env python3
"""Validate a paired C9133 cloud (D1/R2) benchmark result.

CLI contract: exactly one --input PATH option; arguments are parsed strictly
before opening files. The validator recomputes the embedded corpus and
fixture digests and checks D1/R2 parity, raw per-operation samples, raw
storage samples, provider-native billed units, dated pricing metadata, and
per-engine durability / replica metadata. Oracle: the #9133 benchmark
contract (S2.1-S2.3, S2.16) as scoped by #10187 -- a cloud result includes
provider/region/corpus digest, raw D1/R2 storage samples, provider-native
operation units, a dated price source, durability/RPO, and replica
semantics. Local evidence is rejected: cloud and local results are not
comparable and must never share a document.
"""

from __future__ import annotations

import base64
import datetime as dt
import hashlib
import json
import math
import re
import sys
from pathlib import Path
from typing import Any

ENGINES = ("d1", "r2")
PROVIDER = "cloudflare"
ENVIRONMENT_FIELDS = (
    "runner_version", "git_revision", "hardware_model", "cpu_count",
    "memory_bytes", "os_kernel", "runtime_versions", "start_time_utc",
    "cache_mode", "storage_shard_count", "dataset_digest",
)
DIGEST_RE = re.compile(r"sha256:[0-9a-f]{64}")
DATE_RE = re.compile(r"\d{4}-\d{2}-\d{2}")


class ValidationError(ValueError):
    pass


def parse_args(argv: list[str]) -> Path:
    if len(argv) != 2 or argv[0] != "--input" or not argv[1] or argv[1].startswith("--"):
        raise ValidationError("usage: validate_results.py --input PATH")
    return Path(argv[1])


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ValidationError(message)


def is_strict_int(value: Any) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def is_strict_number(value: Any) -> bool:
    return isinstance(value, (int, float)) and not isinstance(value, bool)


def validate_result(document: Any) -> None:
    require(isinstance(document, dict), "result must be an object")
    require(document.get("schema_version") == 1, "schema_version must be 1")
    require(document.get("format") == "id-atlas-cloud-result/v1",
            "format must be id-atlas-cloud-result/v1")
    require(document.get("comparison_scope") == "cloud-only",
            "cloud evidence must be marked cloud-only")
    try:
        corpus = base64.b64decode(document["corpus_bytes_base64"], validate=True)
    except (KeyError, TypeError, ValueError) as exc:
        raise ValidationError("corpus_bytes_base64 must contain the exact corpus bytes") from exc
    digest = "sha256:" + hashlib.sha256(corpus).hexdigest()
    require(document.get("dataset_digest") == digest, "dataset_digest does not match embedded corpus bytes")
    try:
        fixture_bytes = base64.b64decode(document["fixture_bytes_base64"], validate=True)
    except (KeyError, TypeError, ValueError) as exc:
        raise ValidationError("fixture_bytes_base64 must contain the exact workload fixture") from exc
    fixture_digest = "sha256:" + hashlib.sha256(fixture_bytes).hexdigest()
    require(document.get("fixture_digest") == fixture_digest, "fixture_digest does not match embedded fixture bytes")
    try:
        fixture = json.loads(fixture_bytes)
        fixture_operations = fixture["operations"]
        first_payload = next(
            bytes.fromhex(item["input"]["bytes_hex"])
            for item in fixture_operations
            if item["id"] == "blob_put_if_absent" and "bytes_hex" in item["input"]
        )
    except (KeyError, TypeError, ValueError, json.JSONDecodeError, StopIteration) as exc:
        raise ValidationError("embedded workload fixture is malformed") from exc
    require(corpus == first_payload, "corpus bytes do not match the embedded workload payload")
    require(fixture.get("expected_content_id") == digest,
            "fixture expected_content_id differs from independently computed corpus digest")

    cloud = document.get("cloud")
    require(isinstance(cloud, dict), "cloud must be an object")
    require(cloud.get("provider") == PROVIDER, "cloud.provider must be cloudflare")
    region = cloud.get("region")
    require(isinstance(region, str) and bool(region), "cloud.region must be non-empty")
    pricing = cloud.get("pricing")
    require(isinstance(pricing, dict), "cloud.pricing must be an object")
    require(isinstance(pricing.get("source_url"), str) and pricing["source_url"].startswith("https://"),
            "cloud.pricing.source_url must be an https URL")
    retrieved = pricing.get("retrieved_date")
    require(isinstance(retrieved, str) and DATE_RE.fullmatch(retrieved) is not None,
            "cloud.pricing.retrieved_date must be YYYY-MM-DD")
    try:
        dt.date.fromisoformat(retrieved)
    except ValueError as exc:
        raise ValidationError("cloud.pricing.retrieved_date is not a real date") from exc
    require(pricing.get("currency") == "USD", "cloud.pricing.currency must be USD")

    runs = document.get("runs")
    require(isinstance(runs, list) and len(runs) == len(ENGINES), "runs must contain exactly d1 and r2")
    by_engine = {run.get("engine"): run for run in runs if isinstance(run, dict)}
    require(set(by_engine) == set(ENGINES), "runs must contain one d1 and one r2 record")
    operation_samples = document.get("raw_operation_samples")
    require(isinstance(operation_samples, dict) and set(operation_samples) == set(ENGINES),
            "raw_operation_samples must contain both engines")
    engine_state = document.get("engine_state")
    require(isinstance(engine_state, dict) and set(engine_state) == set(ENGINES),
            "engine_state must contain both engines")

    expected_operations = document.get("operation_ids")
    require(isinstance(expected_operations, list) and expected_operations,
            "operation_ids must be a non-empty list")
    require(expected_operations == [item.get("id") for item in fixture_operations],
            "operation_ids differ from embedded fixture operations")
    for engine in ENGINES:
        run = by_engine[engine]
        require(run.get("schema_version") == 1, f"{engine}: schema_version must be 1")
        require(isinstance(run.get("workload_id"), str) and bool(run["workload_id"]),
                f"{engine}: workload_id must be non-empty")
        require(run.get("dataset_digest") == digest, f"{engine}: dataset digest differs from corpus")
        environment = run.get("environment")
        require(isinstance(environment, dict), f"{engine}: environment must be an object")
        require(all(field in environment for field in ENVIRONMENT_FIELDS),
                f"{engine}: environment is missing required fields")
        for field in ("runner_version", "git_revision", "hardware_model", "os_kernel", "start_time_utc"):
            require(isinstance(environment.get(field), str) and bool(environment[field]),
                    f"{engine}: environment.{field} must be non-empty")
        for field in ("cpu_count", "memory_bytes"):
            require(is_strict_int(environment.get(field)) and environment[field] > 0,
                    f"{engine}: environment.{field} must be a positive integer")
        require(environment.get("dataset_digest") == digest, f"{engine}: environment digest differs")
        require(environment.get("cache_mode") in ("cold", "warm"), f"{engine}: invalid cache_mode")
        require(is_strict_int(environment.get("storage_shard_count")) and environment["storage_shard_count"] in (1, 4, 16, 64),
                f"{engine}: invalid storage_shard_count")
        require(isinstance(environment.get("runtime_versions"), dict),
                f"{engine}: runtime_versions must be an object")
        metrics = run.get("metrics")
        require(isinstance(metrics, dict), f"{engine}: metrics must be an object")
        for key in ("p50_ms", "p95_ms", "p99_ms", "throughput_ops_s", "error_rate", "native_billed_units"):
            value = metrics.get(key)
            require(is_strict_number(value) and math.isfinite(value) and value >= 0,
                    f"{engine}: invalid metric {key}")
        require(metrics["p50_ms"] <= metrics["p95_ms"] <= metrics["p99_ms"],
                f"{engine}: latency percentiles must satisfy p50_ms <= p95_ms <= p99_ms")
        require(metrics.get("error_rate", 1) <= 1, f"{engine}: error_rate must be at most 1")
        require(isinstance(metrics.get("durability_rpo"), str) and bool(metrics["durability_rpo"]),
                f"{engine}: metrics.durability_rpo must be non-empty")
        require(isinstance(metrics.get("replica_lag"), str) and bool(metrics["replica_lag"]),
                f"{engine}: metrics.replica_lag must be non-empty")
        correctness = run.get("correctness")
        require(isinstance(correctness, dict) and correctness.get("fixture_digest_verified") is True,
                f"{engine}: fixture digest was not verified")
        require(is_strict_int(correctness.get("provider_calls")) and correctness["provider_calls"] > 0,
                f"{engine}: a cloud result must record provider calls")
        require(correctness.get("reference_transitions_executed_and_matched", 0) > 0,
                f"{engine}: no matched reference transitions recorded")
        require(correctness.get("engine_operation_capability_mappings_checked") == len(expected_operations),
                f"{engine}: capability mapping count differs from operation count")

        samples = operation_samples[engine]
        require(isinstance(samples, list), f"{engine}: operation samples must be a list")
        require(all(isinstance(item, dict) for item in samples),
                f"{engine}: every raw operation sample must be an object")
        require([item.get("operation") for item in samples if isinstance(item, dict)] == expected_operations,
                f"{engine}: raw operation IDs differ from operation_ids")
        for item in samples:
            values = item.get("samples_ms")
            require(isinstance(values, list) and len(values) >= 5,
                    f"{engine}/{item.get('operation')}: expected at least five raw samples")
            require(all(is_strict_number(value) and math.isfinite(value) and value >= 0
                        for value in values), f"{engine}/{item.get('operation')}: invalid sample")
        flat = [value for item in samples for value in item["samples_ms"]]
        require(run.get("raw_samples") == flat, f"{engine}: raw_samples differ from operation samples")
        require(correctness["reference_transitions_executed_and_matched"] == len(flat),
                f"{engine}: matched transition count differs from raw sample count")

        state = engine_state[engine]
        require(isinstance(state, dict), f"{engine}: engine_state entry must be an object")
        require(state.get("provider") == PROVIDER, f"{engine}: engine_state.provider must be cloudflare")
        require(state.get("region") == region, f"{engine}: engine_state.region differs from cloud.region")
        require(isinstance(state.get("durability_rpo"), str) and bool(state["durability_rpo"]),
                f"{engine}: engine_state.durability_rpo must be non-empty")
        require(isinstance(state.get("replica_semantics"), str) and bool(state["replica_semantics"]),
                f"{engine}: engine_state.replica_semantics must be non-empty")
        storage_samples = state.get("storage_samples_bytes")
        require(isinstance(storage_samples, list) and storage_samples,
                f"{engine}: raw storage samples are required")
        require(all(is_strict_int(value) and value >= 0 for value in storage_samples),
                f"{engine}: storage samples must be non-negative integers (bytes)")


def main(argv: list[str]) -> int:
    try:
        input_path = parse_args(argv)
    except ValidationError as exc:
        print(f"usage error: {exc}", file=sys.stderr)
        return 2
    try:
        document = json.loads(input_path.read_text(encoding="utf-8"))
        validate_result(document)
    except (OSError, json.JSONDecodeError, ValidationError) as exc:
        print(f"invalid cloud result: {exc}", file=sys.stderr)
        return 1
    print("cloud result contains matched D1 and R2 evidence with a verified corpus digest")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
