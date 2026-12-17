#!/usr/bin/env python3
"""Oracle: reference hydration returns matching hashes or fails closed without data leaks."""

import hashlib
import importlib.util
import json
from pathlib import Path
import unittest


SCRIPT = Path(__file__).resolve().parents[1] / "embed_storage_bench.py"
SPEC = importlib.util.spec_from_file_location("embed_storage_bench", SCRIPT)
BENCH = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(BENCH)
LIVE_SCRIPT = Path(__file__).resolve().parents[1] / "embed_storage_live.py"
LIVE_SPEC = importlib.util.spec_from_file_location("embed_storage_live", LIVE_SCRIPT)
LIVE = importlib.util.module_from_spec(LIVE_SPEC)
LIVE_SPEC.loader.exec_module(LIVE)


class ReferenceHydrationTest(unittest.TestCase):
    def test_matching_reference_returns_only_the_verified_hash(self):
        body = b"SYNTHETIC_PRIVATE_BODY_MUST_NOT_ESCAPE"
        digest = hashlib.sha256(body).hexdigest()
        self.assertEqual(BENCH.verify_reference(digest, lambda _: body), digest)

    def test_missing_reference_fails_without_including_content(self):
        body = b"SYNTHETIC_PRIVATE_BODY_MUST_NOT_ESCAPE"
        digest = hashlib.sha256(body).hexdigest()
        with self.assertRaises(BENCH.HydrationError) as raised:
            BENCH.verify_reference(digest, lambda _: None)
        self.assertEqual(str(raised.exception), "reference object unavailable")
        self.assertNotIn(body.decode(), str(raised.exception))

    def test_hot_variant_reuses_repeated_query_objects(self):
        result = BENCH.measure(BENCH.synthetic_sample(16), runs=5, cache_mode="both")
        for operation in result["hydration"].values():
            self.assertLess(
                operation["hot"]["r2_class_b_gets"],
                operation["cold"]["r2_class_b_gets"],
            )

    def test_corrupt_reference_fails_without_including_content(self):
        body = b"SYNTHETIC_PRIVATE_BODY_MUST_NOT_ESCAPE"
        digest = hashlib.sha256(body).hexdigest()
        corrupt = b"CORRUPT_PRIVATE_BODY_MUST_NOT_ESCAPE"
        with self.assertRaises(BENCH.HydrationError) as raised:
            BENCH.verify_reference(digest, lambda _: corrupt)
        self.assertEqual(str(raised.exception), "reference object hash mismatch")
        self.assertNotIn(corrupt.decode(), str(raised.exception))

    def test_report_contains_no_raw_body_bytes(self):
        bodies = BENCH.synthetic_sample(16)
        result = BENCH.measure(bodies, runs=2, cache_mode="both")
        serialized = json.dumps(result, sort_keys=True)
        for body in bodies:
            self.assertNotIn(body.decode("ascii"), serialized)

    def test_live_reference_oracle_hashes_a_fixed_generated_sample(self):
        bodies = BENCH.synthetic_sample(128)
        for body in bodies:
            digest = hashlib.sha256(body).hexdigest()
            self.assertEqual(LIVE.verify_reference(digest, body), digest)

    def test_live_reference_oracle_fails_closed_for_absent_and_corrupt_objects(self):
        body = b"SYNTHETIC_BENCH_BODY"
        digest = hashlib.sha256(body).hexdigest()
        for candidate, expected in (
            (None, "reference object unavailable"),
            (b"bad", "reference object hash mismatch"),
        ):
            with (
                self.subTest(expected=expected),
                self.assertRaises(LIVE.BenchmarkError) as raised,
            ):
                LIVE.verify_reference(digest, candidate)
            self.assertEqual(str(raised.exception), expected)
            self.assertNotIn("SYNTHETIC", str(raised.exception))

    def test_live_configuration_rejects_production_venue_names_without_echoing_secrets(
        self,
    ):
        secret_value = "synthetic-secret-value"
        environ = {
            "ATLAS_BENCH_TURSO_URL": "https://atlas-dezren39.aws-us-east-1.turso.io",
            "ATLAS_BENCH_TURSO_TOKEN": secret_value,
            "ATLAS_BENCH_R2_ENDPOINT": "https://account.r2.cloudflarestorage.com",
            "ATLAS_BENCH_R2_BUCKET": "atlas-ledger-production",
            "ATLAS_BENCH_R2_PREFIX": "atlas-hydration-bench-run",
            "ATLAS_BENCH_R2_ACCESS_KEY_ID": "access-key",
            "ATLAS_BENCH_R2_SECRET_ACCESS_KEY": secret_value,
        }
        with self.assertRaises(LIVE.BenchmarkError) as raised:
            LIVE.live_configuration(environ)
        self.assertEqual(
            str(raised.exception),
            "venue must be the isolated benchmark database and R2 test path",
        )
        self.assertNotIn(secret_value, str(raised.exception))

    def test_live_argument_parser_rejects_unknown_flags_before_environment_reads(self):
        with self.assertRaises(SystemExit) as raised:
            LIVE.parse_args(["--sample-size", "1", "--unknwon"])
        self.assertEqual(raised.exception.code, 2)

    def test_live_hrana_decodes_blob_base64_without_exposing_bytes(self):
        encoded = (
            __import__("base64").b64encode(b"SYNTHETIC_BENCH_BODY").decode().rstrip("=")
        )
        self.assertEqual(
            LIVE._hrana_value({"type": "blob", "base64": encoded}),
            b"SYNTHETIC_BENCH_BODY",
        )
        self.assertEqual(
            LIVE._hrana_value({"type": "text", "value": "sample"}), "sample"
        )

    def test_live_report_requires_declared_sample_provenance(self):
        self.assertEqual(
            LIVE.validate_sample_kind("atlas-stratified-64-chunks-64-messages-v1"),
            "atlas-stratified-64-chunks-64-messages-v1",
        )
        with self.assertRaises(LIVE.BenchmarkError):
            LIVE.validate_sample_kind("production-unknown")


if __name__ == "__main__":
    unittest.main()
