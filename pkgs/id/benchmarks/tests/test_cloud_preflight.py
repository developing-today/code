#!/usr/bin/env python3
"""Fixture-only tests for the cloud runner preflight and result validator.

Oracle (#10187, #9133 contract S2.1-S2.3/S2.16): the cloud run starts only
when approved credentials, a finite spend cap, a named region, and a corpus
snapshot whose digest recomputes are all present; a cloud result is
accepted only when its embedded corpus/fixture digests recompute and both
D1 and R2 carry matching raw operation samples, raw storage samples,
provider-native billed units, dated pricing, and durability/replica
metadata. No test makes a provider call.
"""

from __future__ import annotations

import base64
import hashlib
import importlib.util
import json
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parents[1]


def load_module(name: str, path: Path):
    spec = importlib.util.spec_from_file_location(name, path)
    if spec is None or spec.loader is None:
        raise AssertionError(f"could not load {path}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


VALIDATOR = load_module("validate_results", HERE / "validate_results.py")
RUNNER = load_module("run_cloud", HERE / "run_cloud.py")


def require_rejected(call, label: str) -> None:
    try:
        call()
    except (ValueError, SystemExit):
        return
    raise AssertionError(f"oracle failed: {label} was accepted")


def fixture_result():
    corpus = b"abc"
    digest = "sha256:" + hashlib.sha256(corpus).hexdigest()
    fixture = json.dumps({
        "expected_content_id": digest,
        "operations": [{"id": "blob_put_if_absent", "input": {"bytes_hex": "616263"}}],
    }, separators=(",", ":")).encode()
    env = {
        "runner_version": "test", "git_revision": "0" * 40,
        "hardware_model": "fixture", "cpu_count": 1, "memory_bytes": 1,
        "os_kernel": "fixture", "runtime_versions": {"python": "test"},
        "start_time_utc": "2026-11-29T00:00:00Z", "cache_mode": "warm",
        "storage_shard_count": 1, "dataset_digest": digest,
    }
    runs = []
    raw = {}
    state = {}
    for engine in ("d1", "r2"):
        samples = [{"operation": "blob_put_if_absent", "samples_ms": [1.0] * 5}]
        raw[engine] = samples
        runs.append({
            "schema_version": 1, "workload_id": "fixture", "engine": engine,
            "dataset_digest": digest, "environment": env,
            "metrics": {
                "p50_ms": 1.0, "p95_ms": 1.0, "p99_ms": 1.0,
                "throughput_ops_s": 1.0, "error_rate": 0.0,
                "native_billed_units": 5.0,
                "durability_rpo": "0 (synchronous)", "replica_lag": "n/a (single-region fixture)",
            },
            "raw_samples": [1.0] * 5,
            "correctness": {
                "fixture_digest_verified": True,
                "reference_transitions_executed_and_matched": 5,
                "engine_operation_capability_mappings_checked": 1,
                "provider_calls": 5,
            },
        })
        state[engine] = {
            "provider": "cloudflare", "region": "fixture-region",
            "durability_rpo": "0 (synchronous)",
            "replica_semantics": "fixture: single-region, strongly consistent reads",
            "storage_samples_bytes": [3, 3, 3],
        }
    return {
        "schema_version": 1, "format": "id-atlas-cloud-result/v1",
        "comparison_scope": "cloud-only", "workload_id": "fixture",
        "dataset_digest": digest,
        "corpus_bytes_base64": base64.b64encode(corpus).decode(),
        "fixture_bytes_base64": base64.b64encode(fixture).decode(),
        "fixture_digest": "sha256:" + hashlib.sha256(fixture).hexdigest(),
        "operation_ids": ["blob_put_if_absent"],
        "cloud": {
            "provider": "cloudflare", "region": "fixture-region",
            "pricing": {
                "source_url": "https://developers.cloudflare.com/d1/platform/pricing/",
                "retrieved_date": "2026-11-29", "currency": "USD",
            },
        },
        "runs": runs, "raw_operation_samples": raw, "engine_state": state,
    }


def test_valid_fixture_accepted() -> None:
    VALIDATOR.validate_result(fixture_result())


def test_rejections() -> None:
    doc = fixture_result()
    doc["comparison_scope"] = "local-only"
    require_rejected(lambda: VALIDATOR.validate_result(doc), "local-only scope in a cloud result")

    doc = fixture_result()
    doc["runs"][0]["engine"] = "redb"
    require_rejected(lambda: VALIDATOR.validate_result(doc), "local engine in a cloud result")

    doc = fixture_result()
    del doc["cloud"]["pricing"]["retrieved_date"]
    require_rejected(lambda: VALIDATOR.validate_result(doc), "undated pricing")

    doc = fixture_result()
    del doc["runs"][0]["metrics"]["native_billed_units"]
    require_rejected(lambda: VALIDATOR.validate_result(doc), "missing provider-native units")

    doc = fixture_result()
    doc["raw_operation_samples"]["d1"][0]["samples_ms"] = [1.0] * 4
    require_rejected(lambda: VALIDATOR.validate_result(doc), "fewer than five raw samples")

    doc = fixture_result()
    doc["engine_state"]["r2"]["storage_samples_bytes"] = []
    require_rejected(lambda: VALIDATOR.validate_result(doc), "missing raw storage samples")

    doc = fixture_result()
    doc["dataset_digest"] = "sha256:" + "0" * 64
    require_rejected(lambda: VALIDATOR.validate_result(doc), "corpus digest mismatch")

    doc = fixture_result()
    doc["runs"][1]["correctness"]["provider_calls"] = 0
    require_rejected(lambda: VALIDATOR.validate_result(doc), "cloud result with no provider calls")


def preflight_values(tmp: Path, **overrides):
    corpus = tmp / "corpus.bin"
    corpus.write_bytes(b"abc")
    credentials = tmp / "credentials.json"
    credentials.write_text(json.dumps({"account_id": "fixture", "api_token": "fixture"}))
    values = {
        "--credentials": str(credentials), "--spend-cap-usd": "10",
        "--region": "fixture-region", "--corpus": str(corpus),
        "--corpus-digest": "sha256:" + hashlib.sha256(b"abc").hexdigest(),
        "--result": str(tmp / "cloud-run.v1.json"),
    }
    values.update(overrides)
    return values


def test_preflight() -> None:
    with tempfile.TemporaryDirectory() as tmp_dir:
        tmp = Path(tmp_dir)
        envelope = RUNNER.check_preflight(preflight_values(tmp))
        assert envelope["provider_calls"] == 0
        require_rejected(
            lambda: RUNNER.check_preflight(preflight_values(tmp, **{"--spend-cap-usd": "0"})),
            "zero spend cap")
        require_rejected(
            lambda: RUNNER.check_preflight(preflight_values(tmp, **{"--spend-cap-usd": "nan"})),
            "non-finite spend cap")
        require_rejected(
            lambda: RUNNER.check_preflight(preflight_values(tmp, **{"--region": "  "})),
            "blank region")
        require_rejected(
            lambda: RUNNER.check_preflight(
                preflight_values(tmp, **{"--corpus-digest": "sha256:" + "0" * 64})),
            "corpus digest mismatch")
        require_rejected(
            lambda: RUNNER.check_preflight(
                preflight_values(tmp, **{"--credentials": str(tmp / "absent.json")})),
            "missing credentials file")
        bad = tmp / "bad-credentials.json"
        bad.write_text(json.dumps({"account_id": "fixture"}))
        require_rejected(
            lambda: RUNNER.check_preflight(preflight_values(tmp, **{"--credentials": str(bad)})),
            "credentials missing api_token key")


def test_runner_cli_fixture_mode() -> None:
    with tempfile.TemporaryDirectory() as tmp_dir:
        tmp = Path(tmp_dir)
        values = preflight_values(tmp)
        fixture_path = tmp / "fixture-result.json"
        fixture_path.write_text(json.dumps(fixture_result()))
        argv = []
        for key, value in values.items():
            argv += [key, value]
        argv += ["--fixture", str(fixture_path)]
        assert RUNNER.main(argv) == 0
        written = json.loads(Path(values["--result"]).read_text())
        VALIDATOR.validate_result(written)
        # Without --fixture, a passing preflight must not write a result
        # and must not claim a cloud run happened.
        result2 = tmp / "should-not-exist.json"
        values2 = preflight_values(tmp, **{"--result": str(result2)})
        argv2 = []
        for key, value in values2.items():
            argv2 += [key, value]
        assert RUNNER.main(argv2) == 4
        assert not result2.exists()
        # A missing trigger item refuses before any output is written.
        argv3 = [item for item in argv if item != "--region" and item != "fixture-region"]
        assert RUNNER.main(argv3) == 3


def test_validator_cli() -> None:
    with tempfile.TemporaryDirectory() as tmp_dir:
        path = Path(tmp_dir) / "result.json"
        path.write_text(json.dumps(fixture_result()))
        proc = subprocess.run(
            [sys.executable, str(HERE / "validate_results.py"), "--input", str(path)],
            capture_output=True, text=True)
        assert proc.returncode == 0, proc.stderr
        proc = subprocess.run(
            [sys.executable, str(HERE / "validate_results.py"), "--input"],
            capture_output=True, text=True)
        assert proc.returncode == 2


def test_strict_numeric_types_and_percentile_monotonicity() -> None:
    bool_cpu = fixture_result()
    bool_cpu["runs"][0]["environment"]["cpu_count"] = True
    require_rejected(lambda: VALIDATOR.validate_result(bool_cpu), "boolean cpu_count")

    bool_shards = fixture_result()
    bool_shards["runs"][0]["environment"]["storage_shard_count"] = True
    require_rejected(lambda: VALIDATOR.validate_result(bool_shards), "boolean storage_shard_count")

    bool_calls = fixture_result()
    bool_calls["runs"][0]["correctness"]["provider_calls"] = True
    require_rejected(lambda: VALIDATOR.validate_result(bool_calls), "boolean provider_calls")

    bool_storage = fixture_result()
    bool_storage["engine_state"]["d1"]["storage_samples_bytes"] = [True, 3, 3]
    require_rejected(lambda: VALIDATOR.validate_result(bool_storage), "boolean storage_samples_bytes")

    bool_sample = fixture_result()
    bool_sample["raw_operation_samples"]["d1"][0]["samples_ms"] = [True, 1.0, 1.0, 1.0, 1.0]
    bool_sample["runs"][0]["raw_samples"] = [True, 1.0, 1.0, 1.0, 1.0]
    require_rejected(lambda: VALIDATOR.validate_result(bool_sample), "boolean raw sample")

    inverted = fixture_result()
    inverted["runs"][0]["metrics"]["p50_ms"] = 12.0
    inverted["runs"][0]["metrics"]["p95_ms"] = 8.0
    inverted["runs"][0]["metrics"]["p99_ms"] = 5.0
    require_rejected(lambda: VALIDATOR.validate_result(inverted), "inverted latency percentiles")


if __name__ == "__main__":
    test_valid_fixture_accepted()
    test_rejections()
    test_strict_numeric_types_and_percentile_monotonicity()
    test_preflight()
    test_runner_cli_fixture_mode()
    test_validator_cli()
    print("cloud preflight + validator fixture tests passed")
