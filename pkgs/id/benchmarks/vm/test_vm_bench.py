#!/usr/bin/env python3
"""Tests for pkgs/id/benchmarks/vm/check_regression.py (#31724).

Every test names its oracle. Uses stdlib unittest only.
"""

from __future__ import annotations

import copy
import json
import os
import random
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
CHECK_SCRIPT = HERE / "check_regression.py"
BASELINES_PATH = HERE / "baselines.json"
THRESHOLDS_PATH = HERE / "alerting-thresholds.json"
RUNNER_PATH = HERE / "run_vm_bench.mjs"

sys.path.insert(0, str(HERE))
import check_regression  # noqa: E402

sys.path.insert(0, str(HERE / "device"))
import arm64  # noqa: E402


def load_baselines() -> dict:
    return json.loads(BASELINES_PATH.read_text(encoding="utf-8"))


def load_thresholds() -> dict:
    return json.loads(THRESHOLDS_PATH.read_text(encoding="utf-8"))


def make_single_result() -> dict:
    return copy.deepcopy(load_baselines()["results"][1])  # wasm4-micro-wasm


class CheckRegressionTests(unittest.TestCase):
    def test_device_cli_rejects_before_git_or_probe(self) -> None:
        """Oracle: help and usage errors require no git executable or hardware."""
        node = shutil.which("node")
        self.assertIsNotNone(node)
        device = HERE / "device"
        commands = [
            ([sys.executable, "-I", str(device / "arm64.py")], [
                ["out", "--phys"], ["out", "--physical", "--physical"], ["out", "--physical=true"],
                ["--typo", "--physical"], ["", "--physical"], ["out"],
            ]),
            ([node, str(device / "measure.mjs")], [
                ["prepare", "extra"], ["ci", "--typo"], ["desktop-arm64", "out", "--phys"],
                ["android-webview-lowend", "out", "--physical", "--typo"],
            ]),
        ]
        for command, cases in commands:
            with tempfile.TemporaryDirectory() as temp:
                def invoke(args):
                    return subprocess.run(
                        [*command, *args], cwd=temp, capture_output=True, text=True,
                        env={**os.environ, "PATH": ""}, timeout=15, check=False,
                    )

                self.assertEqual(invoke(["--help"]).returncode, 0)
                for args in cases:
                    result = invoke(args)
                    self.assertEqual(result.returncode, 2, result.stderr)
                    self.assertIn(args[-1], result.stderr)
                self.assertEqual(list(Path(temp).iterdir()), [])

    def test_paired_desktop_capture(self) -> None:
        """Oracle: #32784 rejects mixed hosts, stale snapshots and absent input hashes."""
        revision = "c" * 40
        pin = make_single_result()["workload"]
        browser = make_single_result()
        browser["environment"].update(hardwareModel="fixture", osKernel="Linux fixture arm64", gitRevision=revision)
        browser["repetitions"] = 5
        browser["p95SamplesMs"] = [1] * 5
        browser["target"].update(isolation="physical", locality="offline", runtimeName="Chromium")
        browser["workload"]["id"] = "wasm4-micro-wasm-canvas"
        summary = {
            "guestHash": pin["fixtureDigest"], "inputStreamHash": pin["inputStreamHash"],
            "expectedFinalDigest": pin["expectedFinalDigest"], "frames": 120, "reps": 5,
            "v8Reference": {"finalDigest": pin["expectedFinalDigest"]}, "engines": {},
        }
        trends = {
            "guestHash": pin["fixtureDigest"], "inputHash": pin["inputStreamHash"], "revision": revision,
            "target": "desktop-arm64", "firstPlayableMs": [1] * 5, "expected": pin["expectedFinalDigest"],
        }
        native = {"results": []}
        for engine, (name, suffix) in arm64.ENGINES.items():
            row = copy.deepcopy(browser)
            row["workload"]["id"] = pin["id"]
            row["environment"]["gitRevision"] = revision[:9]
            row["target"].update(tier=engine, isolation="isolated", locality="native",
                                 runtimeName=name, runtimeVersion="fixture" + suffix)
            native["results"].append(row)
            summary["engines"][engine] = {"runtimeVersion": "fixture" + suffix, "p95SamplesMs": [1] * 5}
        arm64.verify_pair(browser, native, summary, trends, revision, pin)
        for field, value in (("inputStreamHash", "sha256:" + "a" * 64), ("ticksSkipped", 1),
                             ("seed", 1), ("actualFinalDigest", "stale")):
            bad = copy.deepcopy(native)
            bad["results"][1]["workload"][field] = value
            with self.assertRaises(ValueError):
                arm64.verify_pair(browser, bad, summary, trends, revision, pin)
        with self.assertRaises(KeyError):
            arm64.verify_pair(browser, native, summary, {k: v for k, v in trends.items() if k != "inputHash"},
                              revision, pin)
        with self.assertRaisesRegex(ValueError, "stale capture"):
            arm64.verify_pair(browser, native, summary, {**trends, "revision": "d" * 40}, revision, pin)
        with self.assertRaisesRegex(ValueError, "native engine"):
            arm64.verify_pair(browser, {"results": native["results"][:2]}, summary, trends, revision, pin)
        native["results"][2]["environment"]["hardwareModel"] = "different"
        with self.assertRaisesRegex(ValueError, "hardwareModel"):
            arm64.verify_pair(browser, native, summary, trends, revision, pin)

    def test_self_check_real_baselines(self) -> None:
        """Oracle: baselines.json generated on this host validates cleanly against itself."""
        failures, notices = check_regression.evaluate_suite(
            load_baselines(), load_baselines(), load_thresholds(), strict_budgets=True
        )
        self.assertEqual(failures, [])
        self.assertTrue(any(n.startswith("PHYSICAL-PENDING: android-webview-midrange") for n in notices))
        self.assertTrue(any(n.startswith("PHYSICAL-PENDING: desktop-arm64") for n in notices))

    def test_exact_reference_selection_and_unknown_cpu(self) -> None:
        """Oracle: reverse order, duplicate matches and missing CPU names never mask a regression."""
        rec = make_single_result()
        rec["p95SamplesMs"] = [100.0] * rec["repetitions"]
        for group, field, value in (
            ("target", "runtimeVersion", "other-version"),
            ("target", "guestHash", "sha256:" + "0" * 64),
            ("environment", "hardwareModel", "another host"),
            ("environment", "osKernel", "Linux 6 aarch64"),
            ("environment", "runnerVersion", "another runner"),
            ("workload", "seed", 11),
        ):
            other = make_single_result()
            other[group][field] = value
            for reverse in (False, True):
                suite = load_baselines()
                suite["results"] = [make_single_result(), other]
                if reverse:
                    suite["results"].reverse()
                failures, _ = check_regression.evaluate_suite(rec, suite, load_thresholds())
                self.assertTrue(any("regression detected" in f for f in failures), (field, failures))

        suite = load_baselines()
        suite["results"] = [make_single_result(), make_single_result()]
        failures, _ = check_regression.evaluate_suite(rec, suite, load_thresholds())
        self.assertTrue(any("ambiguous comparable" in f for f in failures))
        rec["environment"]["hardwareModel"] = "unknown"
        _, notes = check_regression.evaluate_suite(rec, rec, load_thresholds())
        self.assertTrue(any(n.startswith("INCOMPARABLE:") for n in notes))

    def test_archived_host_references(self) -> None:
        """Oracle: all five named x86 rows exactly reproduce the reviewed Actions artifacts."""
        baseline = load_baselines()
        archive = HERE / "evidence" / "36101" / "x86_64"
        paths = [archive / "vm-bench-results.json", *sorted((archive / "vm-bench-stdio").glob("*.json"))]
        checked = 0
        for path in paths:
            doc = json.loads(path.read_text(encoding="utf-8"))
            rows, _ = check_regression.unpack_document(doc, "archived")
            for row in rows:
                self.assertIn(row, baseline["results"])
            failures, notes = check_regression.evaluate_suite(doc, baseline, load_thresholds(), strict_budgets=True)
            self.assertEqual(failures, [])
            checked += sum(n.startswith("OK:") for n in notes)
        self.assertEqual(checked, 5)

    def test_hosted_arm64_references(self) -> None:
        """Oracle: 33 exact rows from the ARM64 archive, including 25 distinct registry profiles."""
        baseline = load_baselines()
        archive = HERE / "evidence" / "36101" / "53088560192" / "arm64"
        profiles = set()
        checked = 0
        for path in sorted(archive.rglob("*.json")):
            doc = json.loads(path.read_text(encoding="utf-8"))
            rows, _ = check_regression.unpack_document(doc, "archived")
            self.assertTrue(rows)
            for row in rows:
                self.assertIn(row, baseline["results"])
                self.assertEqual(row["environment"]["gitRevision"], "92fba705")
                self.assertEqual(row["environment"]["hardwareModel"], "arm64 0x41/0xd49")
                self.assertEqual(row["target"]["isolation"], "isolated")
                self.assertEqual(row["workload"]["ticksExecuted"], 120)
                self.assertEqual(row["workload"]["ticksSkipped"], 0)
                if row["workload"]["id"].startswith("adapter-"):
                    profiles.add(row["workload"]["systemId"])
            failures, notes = check_regression.evaluate_suite(doc, baseline, load_thresholds(), strict_budgets=True)
            self.assertEqual(failures, [])
            self.assertEqual(sum(n.startswith("OK:") for n in notes), len(rows), notes)
            checked += len(rows)
        self.assertEqual(checked, 33)
        self.assertEqual(len(profiles), 25)

    def test_hosted_arm64_d84_references(self) -> None:
        """Oracle: first 0xd84 reference and independent repeat both match exactly once, never against 0xd49."""
        baseline = load_baselines()
        for run_id, revision in (("53115515737", "0c436d11"), ("53121235322", "f62cae21")):
            with self.subTest(run_id=run_id):
                archive = HERE / "evidence" / "36101" / run_id / "arm64"
                files = sorted(archive.rglob("*.json"))
                self.assertEqual(len(files), 6)
                profiles, checked = set(), 0
                for path in files:
                    doc = json.loads(path.read_text(encoding="utf-8"))
                    rows, _ = check_regression.unpack_document(doc, "archived")
                    self.assertTrue(rows)
                    for row in rows:
                        self.assertEqual(baseline["results"].count(row), int(run_id == "53115515737"))
                        self.assertEqual(row["environment"]["gitRevision"], revision)
                        self.assertEqual(row["environment"]["hardwareModel"], "arm64 0x41/0xd84")
                        self.assertEqual(row["environment"]["runnerVersion"], "node v22.24.0")
                        self.assertEqual(row["target"]["isolation"], "isolated")
                        self.assertEqual(row["workload"]["ticksExecuted"], 120)
                        self.assertEqual(row["workload"]["ticksSkipped"], 0)
                        other = copy.deepcopy(row)
                        other["environment"]["hardwareModel"] = "arm64 0x41/0xd49"
                        reasons = check_regression.check_comparability(row, other)
                        self.assertTrue(any(reason.startswith("hardwareModel ") for reason in reasons))
                        if row["workload"]["id"].startswith("adapter-"):
                            profiles.add(row["workload"]["systemId"])
                    failures, notes = check_regression.evaluate_suite(doc, baseline, load_thresholds(), strict_budgets=True)
                    self.assertEqual(failures, [])
                    self.assertEqual(sum(n.startswith("OK:") for n in notes), len(rows), notes)
                    checked += len(rows)
                self.assertEqual((checked, len(profiles)), (33, 25))

    def test_hosted_x86_adapter_and_native_references(self) -> None:
        """Oracle: 25 adapter and 3 native rows from the original x86 runner ZIP."""
        baseline = load_baselines()
        archive = HERE / "evidence" / "36101" / "53091288933" / "x86_64"
        profiles = set()
        engines = set()
        checked = 0
        for path in sorted(archive.rglob("*.json")):
            doc = json.loads(path.read_text(encoding="utf-8"))
            rows, _ = check_regression.unpack_document(doc, "archived")
            self.assertTrue(rows)
            for row in rows:
                self.assertIn(row, baseline["results"])
                self.assertEqual(row["environment"]["gitRevision"], "1f5a24b5")
                self.assertEqual(row["environment"]["hardwareModel"], "Intel(R) Xeon(R) 6975P-C")
                self.assertEqual(row["target"]["isolation"], "isolated")
                self.assertEqual(row["workload"]["ticksExecuted"], 120)
                self.assertEqual(row["workload"]["ticksSkipped"], 0)
                if row["workload"]["id"].startswith("adapter-"):
                    profiles.add(row["workload"]["systemId"])
                else:
                    engines.add(row["target"]["runtimeVersion"])
            failures, notes = check_regression.evaluate_suite(doc, baseline, load_thresholds(), strict_budgets=True)
            self.assertEqual(failures, [])
            self.assertEqual(sum(n.startswith("OK:") for n in notes), len(rows), notes)
            checked += len(rows)
        self.assertEqual((checked, len(profiles), len(engines)), (28, 25, 3))

    def test_hosted_x86_8370c_and_9v45_references(self) -> None:
        """Oracle: each model keeps its five early references and adds only 25 adapters and three engines."""
        baseline = load_baselines()
        intel = "Intel(R) Xeon(R) Platinum 8370C CPU @ 2.80GHz"
        amd = "AMD EPYC 9V45 96-Core Processor"
        runs = [
            ("53077266250", "5cc60b0e", intel, (4, 5, 0, 0)),
            ("53121235322", "f62cae21", intel, (6, 33, 25, 3)),
            ("53083185148", "0be4e9ab", amd, (4, 5, 0, 0)),
            ("53127277452", "90cc609f", amd, (6, 33, 25, 3)),
        ]
        for run_id, revision, model, expected in runs:
            with self.subTest(run_id=run_id):
                archive = HERE / "evidence" / "36101" / run_id / "x86_64"
                files = sorted(archive.rglob("*.json"))
                profiles, engines, checked = set(), set(), 0
                for path in files:
                    doc = json.loads(path.read_text(encoding="utf-8"))
                    rows, _ = check_regression.unpack_document(doc, "archived")
                    self.assertTrue(rows)
                    for row in rows:
                        self.assertEqual(row["environment"]["gitRevision"], revision)
                        self.assertEqual(row["environment"]["hardwareModel"], model)
                        self.assertEqual(row["environment"]["runnerVersion"], "node v24.24.0")
                        self.assertEqual(row["target"]["isolation"], "isolated")
                        self.assertEqual(row["workload"]["ticksExecuted"], 120)
                        self.assertEqual(row["workload"]["ticksSkipped"], 0)
                        if path.name == "adapters.json":
                            profiles.add(row["workload"]["systemId"])
                        elif path.name == "vm-bench-x86_64-native.json":
                            engines.add(row["target"]["runtimeVersion"])
                        first = run_id in {"53077266250", "53083185148"} or path.name in {
                            "adapters.json", "vm-bench-x86_64-native.json"
                        }
                        if row["workload"]["id"] == "adapter-wasm4":
                            self.assertEqual(row["timings"]["fuelUsed"], 145)
                        self.assertEqual(baseline["results"].count(row), int(first))
                        other = copy.deepcopy(row)
                        other["environment"]["hardwareModel"] = "Intel(R) Xeon(R) 6975P-C"
                        reasons = check_regression.check_comparability(row, other)
                        self.assertTrue(any(reason.startswith("hardwareModel ") for reason in reasons))
                    failures, notes = check_regression.evaluate_suite(doc, baseline, load_thresholds(), strict_budgets=True)
                    self.assertEqual(failures, [])
                    self.assertEqual(sum(n.startswith("OK:") for n in notes), len(rows), notes)
                    checked += len(rows)
                self.assertEqual((len(files), checked, len(profiles), len(engines)), expected)

    def test_historical_x86_builtin_and_roc_hosts(self) -> None:
        """Oracle: four five-workload runs, with only the second 9V74 run held out for replay."""
        baseline = load_baselines()
        expected = {"chip8-micro-js", "wasm4-micro-wasm", "chip8-roc-host", "superchip-roc-host", "xochip-roc-host"}
        epyc = "AMD EPYC 9V74 80-Core Processor"
        runs = [
            ("53076352901", "a50b4008", epyc),
            ("53078217067", "a72f4fce", "INTEL(R) XEON(R) PLATINUM 8573C"),
            ("53079705925", "5ad383d0", epyc),
            ("53083185148", "0be4e9ab", "AMD EPYC 9V45 96-Core Processor"),
        ]
        for run, revision, model in runs:
            with self.subTest(run=run):
                files = sorted((HERE / "evidence" / "36101" / run / "x86_64").rglob("*.json"))
                self.assertEqual(len(files), 4)
                checked = []
                for path in files:
                    doc = json.loads(path.read_text(encoding="utf-8"))
                    rows, _ = check_regression.unpack_document(doc, "archived")
                    self.assertTrue(rows)
                    for row in rows:
                        self.assertEqual(row["environment"]["hardwareModel"], model)
                        self.assertEqual(row["environment"]["gitRevision"], revision)
                        self.assertEqual(row["environment"]["runnerVersion"], "node v24.24.0")
                        self.assertEqual(row["target"]["isolation"], "isolated")
                        self.assertEqual(row["workload"]["ticksExecuted"], 120)
                        self.assertEqual(row["workload"]["ticksSkipped"], 0)
                        self.assertEqual(baseline["results"].count(row), int(run != "53079705925"))
                        checked.append(row["workload"]["id"])
                    failures, notes = check_regression.evaluate_suite(doc, baseline, load_thresholds(), strict_budgets=True)
                    self.assertEqual(failures, [])
                    self.assertEqual(sum(n.startswith("OK:") for n in notes), len(rows), notes)
                self.assertCountEqual(checked, expected)

    def test_hosted_epyc_references(self) -> None:
        """Oracle: all 33 pre-optimization AMD rows match exactly one reference each."""
        baseline = load_baselines()
        archive = HERE / "evidence" / "36101"
        intel = archive / "53091288933" / "x86_64" / "vm-adapters" / "adapters.json"
        intel_rows = json.loads(intel.read_text(encoding="utf-8"))["results"]
        expected = {row["workload"]["id"]: row for row in intel_rows}
        profiles, engines, other = set(), set(), set()
        checked = 0
        for path in sorted((archive / "53094855794" / "x86_64").rglob("*.json")):
            doc = json.loads(path.read_text(encoding="utf-8"))
            rows, _ = check_regression.unpack_document(doc, "archived")
            self.assertTrue(rows)
            for row in rows:
                self.assertIn(row, baseline["results"])
                self.assertEqual(row["environment"]["gitRevision"], "faa5c1f9")
                self.assertEqual(row["environment"]["hardwareModel"], "AMD EPYC 7763 64-Core Processor")
                self.assertEqual(row["environment"]["runnerVersion"], "node v24.24.0")
                self.assertEqual(row["target"]["isolation"], "isolated")
                self.assertEqual(row["workload"]["ticksExecuted"], 120)
                self.assertEqual(row["workload"]["ticksSkipped"], 0)
                wid = row["workload"]["id"]
                if wid.startswith("adapter-"):
                    profiles.add(wid)
                    self.assertEqual(row["workload"], expected[wid]["workload"])
                    if wid == "adapter-wasm4":
                        self.assertEqual(row["timings"]["fuelUsed"], 145)
                        self.assertEqual(row["timings"]["fuelUsed"], expected[wid]["timings"]["fuelUsed"])
                elif row["target"]["tier"].startswith("wasm"):
                    engines.add(row["target"]["runtimeVersion"])
                else:
                    other.add(wid)
            failures, notes = check_regression.evaluate_suite(doc, baseline, load_thresholds(), strict_budgets=True)
            self.assertEqual(failures, [])
            self.assertEqual(sum(n.startswith("OK:") for n in notes), len(rows), notes)
            checked += len(rows)
        self.assertEqual((checked, len(profiles), len(engines)), (33, 25, 3))
        self.assertEqual(other, {"chip8-micro-js", "wasm4-micro-wasm", "chip8-roc-host",
                                 "superchip-roc-host", "xochip-roc-host"})

    def test_liko12_v2_references_are_distinct_from_v1(self) -> None:
        """Oracle: new save fields must never silently inherit a v1 frame-time reference."""
        baseline = load_baselines()
        archive = HERE / "evidence" / "36101" / "53131260433"
        previous = "sha256:f66619aeaa6d828ad0c59eb629284d40647237dcde321437779962200220b203"
        current = "sha256:d639f2952ecf9ff83b9b6578c70a232315c10c6d8d13c28aa9da83f983e30f75"
        for arch, model, node in (("arm64", "arm64 0x41/0xd49", "node v22.24.0"),
                                  ("x86_64", "AMD EPYC 7763 64-Core Processor", "node v24.24.0")):
            with self.subTest(arch=arch):
                doc = json.loads((archive / arch / "vm-adapters/adapters.json").read_text(encoding="utf-8"))
                rows, _ = check_regression.unpack_document(doc, "archived")
                self.assertEqual(len(rows), 25)
                row, = (r for r in rows if r["workload"]["id"] == "adapter-liko12")
                env, work = row["environment"], row["workload"]
                self.assertEqual((env["gitRevision"], env["hardwareModel"], env["runnerVersion"]),
                                 ("980e722f", model, node))
                self.assertEqual((work["actualFinalDigest"], work["expectedFinalDigest"]), (current, current))
                self.assertEqual((work["ticksExecuted"], work["ticksSkipped"], row["repetitions"]), (120, 0, 3))
                self.assertEqual(baseline["results"].count(row), 1)
                old, = (r for r in baseline["results"] if r["workload"]["id"] == "adapter-liko12"
                        and r["environment"]["hardwareModel"] == model
                        and r["workload"]["expectedFinalDigest"] == previous)
                self.assertEqual(check_regression.check_comparability(row, old), ["expectedFinalDigest mismatch"])
                sample = {**doc, "results": [row]}
                failures, notes = check_regression.evaluate_suite(sample, baseline, load_thresholds(), strict_budgets=True)
                self.assertEqual(failures, [])
                self.assertEqual(sum(note.startswith("OK: adapter-liko12") for note in notes), 1)
                forged = copy.deepcopy(sample)
                forged["results"][0]["workload"]["actualFinalDigest"] = previous
                failures, _ = check_regression.evaluate_suite(forged, baseline, load_thresholds(), strict_budgets=True)
                self.assertTrue(any("determinism mismatch" in item for item in failures))

    def test_wasm4_metering_is_part_of_the_comparison(self) -> None:
        """Oracle: unmetered and metered WASM-4 controls never share p95 references."""
        row = next(r for r in load_baselines()["results"]
                   if r["workload"]["id"] == "adapter-wasm4" and r["timings"]["fuelUsed"] > 0)
        unmetered = copy.deepcopy(row)
        unmetered["timings"]["fuelUsed"] = 0
        for left, right in ((row, unmetered), (unmetered, row)):
            self.assertIn("WASM-4 metering mode mismatch", check_regression.check_comparability(left, right))

    def test_schema_rejects_extra_keys_and_bad_digests_and_bool_numbers(self) -> None:
        """Oracle: vm-result-v1.schema.json additionalProperties=false, sha256 pattern, strict int/number."""
        rec = make_single_result()
        bad_extra = copy.deepcopy(rec)
        bad_extra["extraKey"] = 1
        with self.assertRaises(check_regression.ValidationError):
            check_regression.validate_result(bad_extra)

        bad_nested = copy.deepcopy(rec)
        bad_nested["timings"]["bonusMs"] = 1.0
        with self.assertRaises(check_regression.ValidationError):
            check_regression.validate_result(bad_nested)

        bad_digest = copy.deepcopy(rec)
        bad_digest["workload"]["fixtureDigest"] = "md5:1234"
        with self.assertRaises(check_regression.ValidationError):
            check_regression.validate_result(bad_digest)

        bad_bool_int = copy.deepcopy(rec)
        bad_bool_int["workload"]["seed"] = True
        with self.assertRaises(check_regression.ValidationError):
            check_regression.validate_result(bad_bool_int)

        bad_bool_num = copy.deepcopy(rec)
        bad_bool_num["timings"]["guestMs"] = False
        with self.assertRaises(check_regression.ValidationError):
            check_regression.validate_result(bad_bool_num)

        bad_nan = copy.deepcopy(rec)
        bad_nan["timings"]["guestMs"] = float("nan")
        with self.assertRaises(check_regression.ValidationError):
            check_regression.validate_result(bad_nan)

        bad_inf = copy.deepcopy(rec)
        bad_inf["timings"]["renderMs"] = float("inf")
        with self.assertRaises(check_regression.ValidationError):
            check_regression.validate_result(bad_inf)

        bad_neg = copy.deepcopy(rec)
        bad_neg["timings"]["abiMs"] = -0.1
        with self.assertRaises(check_regression.ValidationError):
            check_regression.validate_result(bad_neg)

    def test_property_fuzz_schema_rejects_corrupted_numeric_fields(self) -> None:
        """Oracle: Property invariant across 150 random corruptions — non-finite, bool, negative timings fail."""
        rng = random.Random(31724)
        fields = list(check_regression.FLOAT_TIMING_FIELDS)
        for _ in range(150):
            rec = make_single_result()
            field = rng.choice(fields)
            kind = rng.choice(["bool", "nan", "inf", "neg", "str"])
            if kind == "bool":
                rec["timings"][field] = rng.choice([True, False])
            elif kind == "nan":
                rec["timings"][field] = float("nan")
            elif kind == "inf":
                rec["timings"][field] = rng.choice([float("inf"), float("-inf")])
            elif kind == "neg":
                rec["timings"][field] = -rng.uniform(0.001, 100.0)
            else:
                rec["timings"][field] = "1.0"
            with self.assertRaises(check_regression.ValidationError, msg=f"{field}={kind}"):
                check_regression.validate_result(rec)

    def test_recursive_privacy_rejection_and_empty_string_remote_phase(self) -> None:
        """Oracle: Privacy invariant — nested forbidden keys and empty strings in remotePhases/degradedReason fail."""
        forbidden_samples = [
            "romBytes",
            "rom_contents",
            "inputTranscript",
            "save_payload",
            "privateSave",
            "apiKey",
            "access_token",
            "secret",
            "password",
            "username",
            "user_id",
            "replayData",
        ]
        for key in forbidden_samples:
            rec = make_single_result()
            rec["budget"]["reasons"] = [{key: "should-fail"}]  # type: ignore[list-item]
            with self.assertRaises(check_regression.ValidationError, msg=f"key={key}"):
                check_regression.validate_result(rec)

        empty_remote = make_single_result()
        empty_remote["remotePhases"]["workerMs"] = ""
        with self.assertRaises(check_regression.ValidationError):
            check_regression.validate_result(empty_remote)

        unknown_with_value = make_single_result()
        unknown_with_value["remotePhases"]["state"] = "unknown"
        unknown_with_value["remotePhases"]["d1Ms"] = 1.2
        with self.assertRaises(check_regression.ValidationError):
            check_regression.validate_result(unknown_with_value)

        wall_cpu = make_single_result()
        wall_cpu["remotePhases"]["wallEqualsCpuClaimed"] = True
        with self.assertRaises(check_regression.ValidationError):
            check_regression.validate_result(wall_cpu)

        empty_degraded = make_single_result()
        empty_degraded["target"]["degradedReason"] = ""
        with self.assertRaises(check_regression.ValidationError):
            check_regression.validate_result(empty_degraded)

    def test_determinism_mismatch_and_silent_tick_skip_fail(self) -> None:
        """Oracle: Determinism invariant (actual == expected digest) and noSilentTickSkip (ticksSkipped == 0)."""
        baseline = load_baselines()
        thresholds = load_thresholds()

        bad_det = make_single_result()
        bad_det["workload"]["actualFinalDigest"] = "sha256:" + "0" * 64
        failures, _ = check_regression.evaluate_suite(bad_det, baseline, thresholds)
        self.assertTrue(any("determinism mismatch" in f for f in failures))

        bad_skip = make_single_result()
        bad_skip["workload"]["ticksSkipped"] = 2
        failures, _ = check_regression.evaluate_suite(bad_skip, baseline, thresholds)
        self.assertTrue(any("silent tick skip" in f for f in failures))

    def test_repeated_p95_regression_gate_semantics(self) -> None:
        """Oracle: >10% repeated p95 across >= minConsecutiveSamples AND > minAbsoluteDeltaMs fails; jitter/spike does not."""
        thresholds = load_thresholds()
        baseline = make_single_result()
        baseline["timings"]["warmFrameP95Ms"] = 5.0
        baseline["timings"]["warmFrameP99Ms"] = 6.0
        baseline["timings"]["warmFrameMaxMs"] = 7.0
        baseline["p95SamplesMs"] = [5.0, 5.0, 5.0]

        # 3 consecutive samples > 5.5ms (+10%) => FAIL
        regressed = copy.deepcopy(baseline)
        regressed["p95SamplesMs"] = [5.7, 5.8, 5.9]
        failures, _ = check_regression.evaluate_suite(regressed, baseline, thresholds)
        self.assertTrue(any("regression detected" in f for f in failures))

        # Single spike => PASS
        spike = copy.deepcopy(baseline)
        spike["p95SamplesMs"] = [9.5, 5.0, 5.0]
        failures, _ = check_regression.evaluate_suite(spike, baseline, thresholds)
        self.assertEqual(failures, [])

        # Exactly +10% (not strictly >10%) => PASS
        edge = copy.deepcopy(baseline)
        edge["p95SamplesMs"] = [5.5, 5.5, 5.5]
        failures, _ = check_regression.evaluate_suite(edge, baseline, thresholds)
        self.assertEqual(failures, [])

        # Tiny sub-ms baseline with >10% relative delta but below minAbsoluteDeltaMs (0.05ms) => PASS
        tiny_base = copy.deepcopy(baseline)
        tiny_base["timings"]["warmFrameP95Ms"] = 0.01
        tiny_cur = copy.deepcopy(tiny_base)
        tiny_cur["p95SamplesMs"] = [0.02, 0.02, 0.02]  # +100%, but delta=0.01 < 0.05
        failures, _ = check_regression.evaluate_suite(tiny_cur, tiny_base, thresholds)
        self.assertEqual(failures, [])

        # Runner mismatch => INCOMPARABLE, not FAIL
        diff_tier = copy.deepcopy(baseline)
        diff_tier["target"]["tier"] = "wasmi"
        diff_tier["p95SamplesMs"] = [10.0, 10.0, 10.0]
        failures, notices = check_regression.evaluate_suite(diff_tier, baseline, thresholds)
        self.assertEqual(failures, [])
        self.assertTrue(any(n.startswith("INCOMPARABLE:") for n in notices))

    def test_physical_pending_result_never_fails(self) -> None:
        """Oracle: physical-pending status is reported honestly without failing regression gate."""
        rec = make_single_result()
        rec["status"] = "physical-pending"
        rec["target"]["tier"] = "android-webview"
        rec["target"]["isolation"] = "physical"
        failures, notices = check_regression.evaluate_suite(rec, load_baselines(), load_thresholds())
        self.assertEqual(failures, [])
        self.assertTrue(any(n.startswith("PHYSICAL-PENDING:") for n in notices))

    def test_cli_strict_3352_negative_cases(self) -> None:
        """Oracle: Operator script argument contract (#3352) exits 2 naming offending arg."""
        bad_argvs = [
            (["--unknown"], "--unknown"),
            (["stray"], "stray"),
            (["--results"], "--results"),
            (["--results=foo.json"], "--results=foo.json"),
            (["--results", "a", "--baseline", "b"], "--thresholds"),
            (["--results", "a", "--results", "b", "--baseline", "c", "--thresholds", "d"], "--results"),
        ]
        for argv, token in bad_argvs:
            proc = subprocess.run(
                [sys.executable, str(CHECK_SCRIPT), *argv],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 2, f"argv={argv} stderr={proc.stderr}")
            self.assertIn(token, proc.stderr)

        help_proc = subprocess.run(
            [sys.executable, str(CHECK_SCRIPT), "--help"],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(help_proc.returncode, 0)
        self.assertIn("usage: check_regression.py", help_proc.stdout)

    def test_end_to_end_fresh_runner_output_passes_gate(self) -> None:
        """Oracle: Fresh run_vm_bench.mjs output passes check_regression.py against committed baselines.json."""
        with tempfile.TemporaryDirectory(prefix="vm-bench-e2e-") as td:
            out_path = Path(td) / "fresh.json"
            bench = subprocess.run(
                [
                    "node",
                    str(RUNNER_PATH),
                    "--workload", "all",
                    "--reps", "3",
                    "--frames", "120",
                    "--tier", "browser-wasm",
                    "--isolation", "isolated",
                    "--locality", "local",
                    "--out", str(out_path),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(bench.returncode, 0, bench.stderr)
            gate = subprocess.run(
                [
                    sys.executable,
                    str(CHECK_SCRIPT),
                    "--results", str(out_path),
                    "--baseline", str(BASELINES_PATH),
                    "--thresholds", str(THRESHOLDS_PATH),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(gate.returncode, 0, gate.stdout + gate.stderr)
            self.assertIn("PHYSICAL-PENDING:", gate.stdout)

    def test_forged_tick_skip_flags_and_proto_privacy_and_multitier_baseline(self) -> None:
        """Oracle: Fail-closed noSilentTickSkip, explicit prototype-key privacy error, and (id, tier, isolation) keying."""
        baseline = load_baselines()
        thresholds = load_thresholds()

        forged = make_single_result()
        forged["workload"]["ticksSkipped"] = 2
        forged["budget"]["noSilentTickSkip"] = False
        forged["budget"]["passed"] = True
        failures, _ = check_regression.evaluate_suite(forged, baseline, thresholds)
        self.assertTrue(any("silent tick skip violated" in f for f in failures), failures)
        self.assertTrue(any("budget.passed=true" in f for f in failures), failures)

        for key in ("__proto__", "constructor", "prototype"):
            rec = make_single_result()
            rec["budget"]["reasons"] = [{key: "bad"}]  # type: ignore[list-item]
            with self.assertRaises(check_regression.ValidationError) as ctx:
                check_regression.validate_result(rec)
            self.assertIn("privacy violation: forbidden key", str(ctx.exception))

        # Multi-tier baseline keying matches exact (id, tier, isolation)
        base_suite = copy.deepcopy(baseline)
        wasmi_base = copy.deepcopy(base_suite["results"][1])
        wasmi_base["target"]["tier"] = "wasmi"
        wasmi_base["timings"]["warmFrameP95Ms"] = 10.0
        wasmi_base["timings"]["warmFrameP99Ms"] = 11.0
        wasmi_base["timings"]["warmFrameMaxMs"] = 12.0
        wasmi_base["p95SamplesMs"] = [10.0, 10.0, 10.0]
        base_suite["results"].append(wasmi_base)

        wasmi_cur = copy.deepcopy(wasmi_base)
        wasmi_cur["p95SamplesMs"] = [12.0, 12.0, 12.0]  # +20% vs wasmi baseline
        failures, notices = check_regression.evaluate_suite(wasmi_cur, base_suite, thresholds)
        self.assertTrue(any("regression detected" in f for f in failures), (failures, notices))

    def test_strict_phase_caps_are_inclusive_at_the_boundary(self) -> None:
        """Oracle: threshold policy (doc section 4) — `value <= cap` passes, only `value > cap` fails."""
        thresholds = load_thresholds()
        cap = thresholds["phaseThresholdsMs"]["coldLaunchMs"]
        at_cap = make_single_result()
        at_cap["timings"]["coldLaunchMs"] = cap
        failures, _ = check_regression.evaluate_suite(
            at_cap, load_baselines(), thresholds, strict_budgets=True
        )
        self.assertEqual(failures, [])
        over = make_single_result()
        over["timings"]["coldLaunchMs"] = cap + 0.001
        failures, _ = check_regression.evaluate_suite(
            over, load_baselines(), thresholds, strict_budgets=True
        )
        self.assertTrue(any("coldLaunchMs" in f for f in failures))

    def test_cross_field_and_comparability_checks(self) -> None:
        """Oracle: vm-result-v1 schema cross-field invariants and tighter comparability matrix."""
        bad_degraded = make_single_result()
        bad_degraded["target"]["supportedMode"] = "degraded"
        bad_degraded["target"]["degradedReason"] = None
        with self.assertRaises(check_regression.ValidationError):
            check_regression.validate_result(bad_degraded)

        bad_reps = make_single_result()
        bad_reps["repetitions"] = 4
        with self.assertRaises(check_regression.ValidationError):
            check_regression.validate_result(bad_reps)

        base = make_single_result()
        for mutate, expected in [
            (lambda r: r["target"].__setitem__("locality", "offline"), "locality"),
            (lambda r: r["workload"].__setitem__("frameCount", 60), "frameCount"),
            (lambda r: r["environment"].__setitem__("hardwareModel", "Other CPU"), "hardwareModel"),
            (lambda r: r["environment"].__setitem__("cpuCount", 8), "cpuCount"),
            (lambda r: r["target"].__setitem__("runtimeName", "other-vm"), "runtimeName"),
            (lambda r: r["workload"].__setitem__("profileId", "alt-profile"), "profileId"),
        ]:
            cur = copy.deepcopy(base)
            mutate(cur)
            mismatches = check_regression.check_comparability(cur, base)
            self.assertTrue(any(expected in m for m in mismatches), (expected, mismatches))


if __name__ == "__main__":
    unittest.main()
