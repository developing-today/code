#!/usr/bin/env python3
"""Measure an isolated Turso/R2 hydration fixture without exposing content.

CLI contract: --sample-size N --runs N --cache cold|hot|both. All options
are parsed strictly before environment access or network requests. The only
accepted venue is a dedicated atlas-hydration-bench Turso database and an R2
bucket/prefix containing "bench". Credentials are environment-only.

Usage: python3 -I pkgs/atlas-search/tools/embed_storage_live.py
       [--sample-size N] [--runs N] [--cache cold|hot|both]

Required environment: ATLAS_BENCH_TURSO_URL, ATLAS_BENCH_TURSO_TOKEN,
ATLAS_BENCH_R2_ENDPOINT, ATLAS_BENCH_R2_BUCKET, ATLAS_BENCH_R2_PREFIX,
ATLAS_BENCH_R2_ACCESS_KEY_ID, ATLAS_BENCH_R2_SECRET_ACCESS_KEY.
"""

import argparse
import base64
import hashlib
import hmac
import json
import math
import os
import sys
import urllib.error
import urllib.parse
import urllib.request
from datetime import datetime, timezone
from time import perf_counter_ns


CLASS_A_USD_PER_MILLION = 4.50
CLASS_B_USD_PER_MILLION = 0.36
OPERATIONS = (("get-chunk", 1), ("expand", 5), ("with-message", 5))
SAMPLE_KINDS = {
    "synthetic-v1",
    "atlas-stratified-64-chunks-64-messages-v1",
}


class BenchmarkError(RuntimeError):
    """Safe error whose message never contains fixture bytes or credentials."""


def percentile(values, fraction):
    ordered = sorted(values)
    return ordered[max(0, math.ceil(fraction * len(ordered)) - 1)]


def verify_reference(expected_hash, body):
    if body is None:
        raise BenchmarkError("reference object unavailable")
    if not isinstance(body, bytes) or hashlib.sha256(body).hexdigest() != expected_hash:
        raise BenchmarkError("reference object hash mismatch")
    return expected_hash


def validate_sample_kind(value):
    if value not in SAMPLE_KINDS:
        raise BenchmarkError("fixture sample provenance is missing or unknown")
    return value


def live_configuration(environ):
    names = {
        "url": "ATLAS_BENCH_TURSO_URL",
        "token": "ATLAS_BENCH_TURSO_TOKEN",
        "endpoint": "ATLAS_BENCH_R2_ENDPOINT",
        "bucket": "ATLAS_BENCH_R2_BUCKET",
        "prefix": "ATLAS_BENCH_R2_PREFIX",
        "access": "ATLAS_BENCH_R2_ACCESS_KEY_ID",
        "secret": "ATLAS_BENCH_R2_SECRET_ACCESS_KEY",
    }
    config = {key: environ.get(name, "") for key, name in names.items()}
    if any(not value for value in config.values()):
        raise BenchmarkError("live venue is missing required environment variables")
    url = urllib.parse.urlparse(config["url"])
    endpoint = urllib.parse.urlparse(config["endpoint"])
    bucket = config["bucket"].lower()
    prefix = config["prefix"].strip("/")
    if (
        url.scheme != "https"
        or not url.hostname
        or not url.hostname.startswith("atlas-hydration-bench-")
        or not url.hostname.endswith(".turso.io")
        or endpoint.scheme != "https"
        or not endpoint.hostname
        or not endpoint.hostname.endswith(".r2.cloudflarestorage.com")
        or "bench" not in bucket
        or any(marker in bucket for marker in ("prod", "backup", "ledger"))
        or not prefix.startswith("atlas-hydration-bench-")
    ):
        raise BenchmarkError(
            "venue must be the isolated benchmark database and R2 test path"
        )
    config["prefix"] = prefix
    return config


def _hrana_arg(value):
    if isinstance(value, int):
        return {"type": "integer", "value": str(value)}
    return {"type": "text", "value": str(value)}


def _hrana_value(value):
    kind = value.get("type")
    if kind == "integer":
        return int(value["value"])
    if kind == "blob":
        encoded = value.get("base64", value.get("value"))
        if not isinstance(encoded, str):
            raise BenchmarkError("Turso returned an invalid blob value")
        encoded += "=" * (-len(encoded) % 4)
        try:
            return base64.b64decode(encoded)
        except Exception:
            raise BenchmarkError("Turso returned an invalid blob encoding") from None
    if kind == "text":
        return value["value"]
    if kind == "null":
        return None
    raise BenchmarkError("Turso returned an unsupported value type")


class LiveVenue:
    def __init__(self, config, opener=urllib.request.urlopen):
        self.config = config
        self.opener = opener
        self.r2_gets = 0

    def turso(self, sql, args):
        body = json.dumps(
            {
                "requests": [
                    {
                        "type": "execute",
                        "stmt": {"sql": sql, "args": [_hrana_arg(a) for a in args]},
                    },
                    {"type": "close"},
                ]
            }
        ).encode()
        request = urllib.request.Request(
            self.config["url"].rstrip("/") + "/v2/pipeline",
            data=body,
            method="POST",
            headers={
                "Authorization": "Bearer " + self.config["token"],
                "Content-Type": "application/json",
            },
        )
        try:
            with self.opener(request, timeout=30) as response:
                result = json.loads(response.read())
        except Exception:
            raise BenchmarkError("Turso benchmark request failed") from None
        entries = result.get("results", [])
        if not entries or entries[0].get("type") != "ok":
            raise BenchmarkError("Turso benchmark query failed")
        result_set = entries[0].get("response", {}).get("result", {})
        columns = [column["name"] for column in result_set.get("cols", [])]
        return [
            {columns[i]: _hrana_value(value) for i, value in enumerate(row)}
            for row in result_set.get("rows", [])
        ]

    @staticmethod
    def _signing_key(secret, date_stamp):
        def sign(key, message):
            return hmac.new(key, message.encode(), hashlib.sha256).digest()

        date_key = sign(("AWS4" + secret).encode(), date_stamp)
        return sign(sign(sign(date_key, "auto"), "s3"), "aws4_request")

    def r2_get(self, digest):
        key = f"{self.config['prefix']}/{digest}"
        path = "/" + urllib.parse.quote(self.config["bucket"], safe="")
        path += "/" + urllib.parse.quote(key, safe="/")
        endpoint = self.config["endpoint"].rstrip("/")
        host = urllib.parse.urlparse(endpoint).netloc
        now = datetime.now(timezone.utc)
        amz_date = now.strftime("%Y%m%dT%H%M%SZ")
        date_stamp = now.strftime("%Y%m%d")
        payload_hash = hashlib.sha256(b"").hexdigest()
        signed_headers = "host;x-amz-content-sha256;x-amz-date"
        canonical_headers = (
            f"host:{host}\nx-amz-content-sha256:{payload_hash}\nx-amz-date:{amz_date}\n"
        )
        canonical = "\n".join(
            ["GET", path, "", canonical_headers, signed_headers, payload_hash]
        )
        scope = f"{date_stamp}/auto/s3/aws4_request"
        string_to_sign = "\n".join(
            [
                "AWS4-HMAC-SHA256",
                amz_date,
                scope,
                hashlib.sha256(canonical.encode()).hexdigest(),
            ]
        )
        signature = hmac.new(
            self._signing_key(self.config["secret"], date_stamp),
            string_to_sign.encode(),
            hashlib.sha256,
        ).hexdigest()
        authorization = (
            "AWS4-HMAC-SHA256 "
            f"Credential={self.config['access']}/{scope}, "
            f"SignedHeaders={signed_headers}, Signature={signature}"
        )
        request = urllib.request.Request(
            endpoint + path,
            headers={
                "Authorization": authorization,
                "x-amz-content-sha256": payload_hash,
                "x-amz-date": amz_date,
            },
        )
        try:
            with self.opener(request, timeout=30) as response:
                body = response.read()
        except Exception:
            raise BenchmarkError("R2 benchmark request failed") from None
        self.r2_gets += 1
        return body

    def sample(self, sample_size):
        rows = self.turso(
            "SELECT sample_id, body, sha256 FROM benchmark_items "
            "WHERE sample_id < ? ORDER BY sample_id",
            [sample_size],
        )
        if len(rows) != sample_size:
            raise BenchmarkError("Turso fixture has the wrong sample size")
        bodies = []
        for row in rows:
            body = row["body"]
            if hashlib.sha256(body).hexdigest() != row["sha256"]:
                raise BenchmarkError("Turso fixture hash mismatch")
            bodies.append(body)
        metadata = self.turso(
            "SELECT value FROM benchmark_metadata WHERE key = ?",
            ["sample_kind"],
        )
        if len(metadata) != 1:
            raise BenchmarkError("fixture sample provenance is missing")
        return rows, bodies, validate_sample_kind(metadata[0]["value"])

    def measure(self, rows, bodies, runs, cache_mode):
        variants = ["cold", "hot"] if cache_mode == "both" else [cache_mode]
        hashes = [row["sha256"] for row in rows]
        unique_sizes = {digest: len(body) for digest, body in zip(hashes, bodies)}
        output = {}
        for operation, width in OPERATIONS:
            output[operation] = {}
            selected = rows[: min(width, len(rows))]
            sample_ids = [row["sample_id"] for row in selected]
            digests = [row["sha256"] for row in selected]
            placeholders = ",".join("?" for _ in sample_ids)
            for variant in variants:
                cache = {}
                turso_times = []
                r2_times = []
                start_gets = self.r2_gets
                for _ in range(runs):
                    before = perf_counter_ns()
                    fetched = self.turso(
                        "SELECT sample_id, body, sha256 FROM benchmark_items "
                        f"WHERE sample_id IN ({placeholders})",
                        sample_ids,
                    )
                    by_id = {row["sample_id"]: row for row in fetched}
                    for sample_id, digest in zip(sample_ids, digests):
                        row = by_id.get(sample_id)
                        if row is None or row["sha256"] != digest:
                            raise BenchmarkError("Turso read hash mismatch")
                        if hashlib.sha256(row["body"]).hexdigest() != digest:
                            raise BenchmarkError("Turso read hash mismatch")
                    turso_times.append((perf_counter_ns() - before) / 1_000_000)

                    before = perf_counter_ns()
                    for digest in digests:
                        if variant == "hot" and digest in cache:
                            body = cache[digest]
                        else:
                            body = self.r2_get(digest)
                            if variant == "hot":
                                cache[digest] = body
                        verify_reference(digest, body)
                    r2_times.append((perf_counter_ns() - before) / 1_000_000)
                output[operation][variant] = {
                    "turso_ms": {
                        "p50": round(percentile(turso_times, 0.50), 6),
                        "p95": round(percentile(turso_times, 0.95), 6),
                    },
                    "reference_ms": {
                        "p50": round(percentile(r2_times, 0.50), 6),
                        "p95": round(percentile(r2_times, 0.95), 6),
                    },
                    "r2_class_b_gets": self.r2_gets - start_gets,
                }
        source_bytes = sum(map(len, bodies))
        reference_bytes = sum(unique_sizes.values())
        gets = self.r2_gets
        return {
            "source_bytes": source_bytes,
            "reference_bytes": reference_bytes,
            "unique_objects": len(unique_sizes),
            "dedup_ratio": round(source_bytes / reference_bytes, 6),
            "r2_class_a_puts": len(unique_sizes),
            "r2_class_b_gets": gets,
            "r2_request_cost_usd": round(
                len(unique_sizes) * CLASS_A_USD_PER_MILLION / 1_000_000
                + gets * CLASS_B_USD_PER_MILLION / 1_000_000,
                12,
            ),
            "hydration": output,
        }


def live_report(config, sample_size, runs, cache_mode):
    venue = LiveVenue(config)
    rows, bodies, sample_kind = venue.sample(sample_size)
    fingerprint = hashlib.sha256(
        b"atlas-hydration-sample/v1\x00"
        + b"".join(bytes.fromhex(row["sha256"]) for row in rows)
    ).hexdigest()
    return {
        "format": "atlas-embed-storage-bench/v1",
        "venue": "isolated Turso + R2 test fixture",
        "sample_provenance": sample_kind,
        "sample_fingerprint_sha256": fingerprint,
        "sample_size": sample_size,
        "runs_per_operation_variant": runs,
        "cache": cache_mode,
        "measurement_scope": "local client-to-service HTTPS latency; no Atlas production data",
        "r2_cost_rates_usd_per_million": {
            "class_a": CLASS_A_USD_PER_MILLION,
            "class_b": CLASS_B_USD_PER_MILLION,
        },
        "result": venue.measure(rows, bodies, runs, cache_mode),
        "limitations": [
            "sample is one deterministic 64-chunk/64-message stratum, not a whole-corpus study"
            if sample_kind == "atlas-stratified-64-chunks-64-messages-v1"
            else "fixture is deterministic synthetic content, not an Atlas corpus sample",
            "latency includes the local client and network path from this host",
            "R2 costs are arithmetic estimates from standard rates, not billed usage",
        ],
    }


def parse_args(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--sample-size", type=int, default=128)
    parser.add_argument("--runs", type=int, default=30)
    parser.add_argument("--cache", choices=("cold", "hot", "both"), default="both")
    args = parser.parse_args(argv)
    if not 1 <= args.sample_size <= 100_000:
        parser.error("--sample-size must be between 1 and 100000")
    if not 1 <= args.runs <= 100_000:
        parser.error("--runs must be between 1 and 100000")
    return args


def main(argv=None):
    # Strict full-argv parsing completes before environment or network access.
    args = parse_args(argv)
    try:
        config = live_configuration(os.environ)
        report = live_report(config, args.sample_size, args.runs, args.cache)
    except BenchmarkError as error:
        print(f"atlas hydration benchmark: {error}", file=sys.stderr)
        return 1
    print(json.dumps(report, sort_keys=True, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
