"""Offline mesh contract tests. All fixtures are synthetic, never measurement evidence.

Oracles: complete directed-graph model, nearest-rank definition, explicit inclusive
policy inequalities, and permutation invariance. CLI oracle: argparse usage exit 2
must precede attempts to open the deliberately nonexistent input.
"""

import copy
import importlib.util
import itertools
import json
import math
from pathlib import Path
import random
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).resolve().parents[1] / "bin" / "validate_rtt_mesh.py"
spec = importlib.util.spec_from_file_location("validate_rtt_mesh", SCRIPT)
mesh = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mesh)


def fixture():
    return {
        "sites": ["a", "b", "c"],
        "paths": [
            {
                "source": a,
                "destination": b,
                "duration_seconds": 86400,
                "samples_ms": [1, 2, 3, 4, None],
            }
            for a, b in itertools.permutations(["a", "b", "c"], 2)
        ],
    }


class MeshTests(unittest.TestCase):
    def validate(self, data, **overrides):
        policy = dict(max_p95_ms=4, max_loss_fraction=0.2, min_successful_samples=2)
        policy.update(overrides)
        return mesh.validate_mesh(data, **policy)

    def test_missing_reverse_path(self):
        """Oracle: every ordered distinct site pair must occur exactly once."""
        data = fixture()
        data["paths"] = [
            p for p in data["paths"] if (p["source"], p["destination"]) != ("b", "a")
        ]
        with self.assertRaisesRegex(ValueError, "missing"):
            self.validate(data)

    def test_nearest_rank_and_inclusive_boundaries(self):
        """Oracle: rank ceil(q*n), p95 <= max, loss <= max, duration >= day."""
        result = self.validate(fixture())
        self.assertTrue(result["passed"])
        path = result["paths"][0]
        self.assertEqual((path["p50_ms"], path["p95_ms"], path["p99_ms"]), (2, 4, 4))
        self.assertEqual(path["loss_fraction"], 0.2)
        self.assertFalse(self.validate(fixture(), max_p95_ms=3.999)["passed"])
        self.assertFalse(self.validate(fixture(), max_loss_fraction=0.199)["passed"])
        self.assertFalse(self.validate(fixture(), min_successful_samples=5)["passed"])
        self.assertTrue(self.validate(fixture(), min_successful_samples=4)["passed"])

    def test_invalid_samples(self):
        """Oracle: successful samples are finite, nonnegative real numbers, not bool."""
        for value in [
            True,
            False,
            float("nan"),
            float("inf"),
            -float("inf"),
            -1,
            "1",
            {},
            [],
        ]:
            with self.subTest(value=value):
                data = fixture()
                data["paths"][0]["samples_ms"].append(value)
                with self.assertRaises(ValueError):
                    self.validate(data)

    def test_durations_and_empty_samples(self):
        """Oracle: each declared interval spans at least 86400 seconds."""
        for value in [86399.99, 0, -1, True, None, "86400", float("nan"), float("inf")]:
            data = fixture()
            data["paths"][0]["duration_seconds"] = value
            with self.subTest(value=value), self.assertRaises(ValueError):
                self.validate(data)
        for samples in [[], [None, None], [1, None]]:
            data = fixture()
            data["paths"][0]["samples_ms"] = samples
            self.assertFalse(self.validate(data)["passed"])

    def test_duplicate_unknown_and_self_paths(self):
        """Oracle: six edges of a three-vertex loop-free complete directed graph."""
        data = fixture()
        data["paths"].append(copy.deepcopy(data["paths"][0]))
        with self.assertRaisesRegex(ValueError, "duplicate"):
            self.validate(data)
        for destination in ["a", "unknown", None, []]:
            data = fixture()
            data["paths"][0]["destination"] = destination
            with self.subTest(destination=destination), self.assertRaises(ValueError):
                self.validate(data)

    def test_strict_schema(self):
        """Oracle: exact record keys and exactly three unique nonblank site strings."""
        for sites in [["a", "b"], ["a", "a", "b"], ["a", "b", " "], ["a", "b", 3]]:
            data = fixture()
            data["sites"] = sites
            with self.subTest(sites=sites), self.assertRaises(ValueError):
                self.validate(data)
        for data in [None, [], {}, {**fixture(), "extra": 1}]:
            with self.assertRaises(ValueError):
                self.validate(data)
        data = fixture()
        data["paths"][0]["typo"] = 1
        with self.assertRaises(ValueError):
            self.validate(data)

    def test_policy_validation(self):
        """Oracle: finite nonnegative RTT; fractional loss in [0,1]; integer count >=2."""
        for key, values in {
            "max_p95_ms": [-1, True, float("nan"), float("inf")],
            "max_loss_fraction": [-0.01, 1.01, True, float("nan")],
            "min_successful_samples": [0, 1, True, 2.5],
        }.items():
            for value in values:
                with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                    self.validate(fixture(), **{key: value})

    def test_order_invariance(self):
        """Oracle: all site permutations and seeded edge/sample permutations preserve report."""
        baseline = self.validate(fixture())
        rng = random.Random(2292)
        for sites in itertools.permutations(["a", "b", "c"]):
            for _ in range(20):
                data = fixture()
                data["sites"] = list(sites)
                rng.shuffle(data["paths"])
                for path in data["paths"]:
                    rng.shuffle(path["samples_ms"])
                self.assertEqual(self.validate(data), baseline)

    def test_generated_nearest_rank(self):
        """Oracle: nearest rank via math.ceil, independent of integer implementation."""
        rng = random.Random(2292)
        for n in range(2, 102):
            samples = [rng.randrange(1000) / 10 for _ in range(n)]
            data = fixture()
            for path in data["paths"]:
                path["samples_ms"] = samples[:]
            result = self.validate(data, max_p95_ms=100)
            for percent in [50, 95, 99]:
                expected = sorted(samples)[math.ceil(percent / 100 * n) - 1]
                self.assertEqual(result["paths"][0][f"p{percent}_ms"], expected)

    def test_cli_strict_before_read(self):
        """Oracle: invalid CLI exits 2 with usage, never nonexistent-file error."""
        base = [
            sys.executable,
            str(SCRIPT),
            "--input",
            "/nonexistent/rtt-mesh.json",
            "--max-p95-ms",
            "4",
            "--max-loss-fraction",
            "0.2",
            "--min-successful-samples",
            "2",
        ]
        for extra in [
            ["--unknown"],
            ["stray"],
            ["--max-p95-ms"],
            ["--max-p95", "4"],
            ["--max-p95-ms", "nan"],
            ["--min-successful-samples", "1"],
        ]:
            run = subprocess.run(base + extra, capture_output=True, text=True)
            with self.subTest(extra=extra):
                self.assertEqual(run.returncode, 2)
                self.assertIn("usage:", run.stderr)
                self.assertNotIn("No such file", run.stderr)

    def test_cli_json_and_exit_codes(self):
        """Oracle: valid pass=0, gate failure=1, malformed input=2, JSON metrics retained."""
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "mesh.json"
            path.write_text(json.dumps(fixture()))
            base = [
                sys.executable,
                str(SCRIPT),
                f"--input={path}",
                "--max-p95-ms=4",
                "--max-loss-fraction=0.2",
                "--min-successful-samples=2",
            ]
            run = subprocess.run(base, capture_output=True, text=True)
            self.assertEqual(run.returncode, 0, run.stderr)
            self.assertTrue(json.loads(run.stdout)["passed"])
            run = subprocess.run(
                base + ["--max-p95-ms=3"], capture_output=True, text=True
            )
            self.assertEqual(run.returncode, 1)
            self.assertFalse(json.loads(run.stdout)["passed"])
            for raw in ['{"sites":[],"sites":[]}', '{"sites":NaN}', "[]", "{"]:
                path.write_text(raw)
                run = subprocess.run(base, capture_output=True, text=True)
                self.assertEqual(run.returncode, 2)
                self.assertNotIn("Traceback", run.stderr)


if __name__ == "__main__":
    unittest.main()
