"""Conformance evidence must not turn a skipped or stale test into a pass."""

from contextlib import redirect_stderr, redirect_stdout
from copy import deepcopy
from io import StringIO
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

SCRIPT_DIR = str(Path(__file__).resolve().parent)
if SCRIPT_DIR not in sys.path:
    sys.path.insert(0, SCRIPT_DIR)

from roc_package_conformance import (
    base_rows, check, combine, emit_json, generate, main, markdown, read_record,
    record_status, render_checked, verdict,
)

ROOT = Path(".")
SOURCE = {"revision": "a" * 40, "roc": "pinned"}
ROWS = [
    {"package": "id-alpha", "modules": ["Alpha"], "import_policy": "zero-dependency", "import_tier": "zero-dependency",
     "fixture": "packages/id-alpha/tests/package.roc"},
    {"package": "id-beta", "modules": ["Beta"], "import_policy": "unclassified", "import_tier": "external", "fixture": None},
    {"package": "id-gamma", "modules": ["Gamma"], "import_policy": "unclassified", "import_tier": "external",
     "fixture": "packages/id-gamma/tests/package.roc"},
]


def completed(code=0, stdout="All (4) tests passed in 0.3 ms.\n"):
    return subprocess.CompletedProcess(["roc"], code, stdout)


class Conformance(unittest.TestCase):
    def evidence_file(self, name, text):
        temporary = TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        path = Path(temporary.name) / name
        path.write_text(text, encoding="utf-8")
        return str(path)

    def test_dedicated_external_must_be_listed_and_is_not_a_shared_guess(self):
        external = "scripts/roc-fixtures/portions/package.roc"
        own = "packages/id-portions/tests/package.roc"
        shared = "packages/id-starter-witness/package.roc"
        item = {"package": "id-portions", "manifest": "packages/id-portions/package.roc",
                "modules": ["Portions"], "import_policy": "zero-dependency", "import_tier": "zero-dependency"}
        for observed, expected in [([external, shared], external),
                                   ([own, external], own), ([shared], None), ([], None)]:
            with self.subTest(observed=observed), patch("roc_package_conformance.package_inventory",
                    return_value=[dict(item, consumer_manifests=observed)]):
                self.assertEqual(next(base_rows(ROOT))["fixture"], expected)
        unrelated = dict(item, package="id-other", manifest="packages/id-other/package.roc",
                         consumer_manifests=[external])
        with patch("roc_package_conformance.package_inventory", return_value=[unrelated]):
            self.assertIsNone(next(base_rows(ROOT))["fixture"])

    def test_only_canonical_starter_manifest_counts_as_standalone_witness(self):
        canonical = "packages/id-starter-witness/package.roc"
        item = {"package": "id-starter-witness", "manifest": canonical,
                "modules": ["Witness"], "import_policy": "unclassified", "import_tier": "external",
                "consumer_manifests": []}
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            with patch("roc_package_conformance.package_inventory", return_value=[item]):
                self.assertIsNone(next(base_rows(root))["fixture"])
                (root / canonical).parent.mkdir(parents=True)
                (root / canonical).write_text("package [Witness] {}", encoding="utf-8")
                self.assertEqual(next(base_rows(root))["fixture"], canonical)
                item["manifest"] = "packages/id-starter-witness/renamed.roc"
                self.assertIsNone(next(base_rows(root))["fixture"])
                item.update(package="id-unrelated", manifest=canonical)
                self.assertIsNone(next(base_rows(root))["fixture"])

    def test_only_one_positive_total_and_success_qualify(self):
        self.assertEqual(verdict(completed()), ("suite-passed", 4))
        self.assertEqual(verdict(completed(stdout="\x1b[32mAll (1) tests passed in 2 ms.\x1b[0m\n")),
                         ("suite-passed", 1))
        for code, text in [(0, ""), (0, "All (0) tests passed in 0 ms."),
                           (1, completed().stdout), (0, completed().stdout * 2)]:
            with self.subTest(code=code, text=text):
                self.assertEqual(verdict(completed(code, text)), ("failed", None))

    def record(self, selected={"id-alpha"}, simulated=None):
        calls = []

        def run(root, args, *, timeout):
            calls.append((root, args, timeout))
            return completed() if simulated is None else simulated()

        with patch("roc_package_conformance.identity", return_value=SOURCE), \
             patch("roc_package_conformance.base_rows", side_effect=lambda _: iter(deepcopy(ROWS))):
            return generate(ROOT, selected, run=run), calls

    def test_render_requires_fresh_evidence_without_running_fixtures(self):
        data, _ = self.record()
        with patch("roc_package_conformance.identity", return_value=SOURCE), \
             patch("roc_package_conformance.base_rows", return_value=iter(ROWS)), \
             patch("roc_package_conformance.generate") as generate_mock:
            self.assertIn("suite-passed (4)", render_checked(ROOT, data))
            generate_mock.assert_not_called()
        data["revision"] = "z" * 40
        with patch("roc_package_conformance.identity", return_value=SOURCE):
            with self.assertRaisesRegex(ValueError, "stale record"):
                render_checked(ROOT, data)

    def verify(self, data, source=SOURCE, rows=ROWS, required=()):
        with patch("roc_package_conformance.identity", return_value=source), \
             patch("roc_package_conformance.base_rows", return_value=iter(rows)):
            return check(ROOT, data, required=required)

    def test_import_tier_is_freshness_checked_independently_of_claim_and_pass(self):
        data, _ = self.record({"id-gamma"})
        self.assertEqual(data["schema"], 2)
        self.assertEqual(data["packages"][2]["import_policy"], "unclassified")
        self.assertEqual(data["packages"][2]["import_tier"], "external")
        self.assertIn("unclassified | external |", markdown(data))
        changed = deepcopy(data)
        changed["packages"][2]["import_tier"] = "pure"
        with self.assertRaisesRegex(ValueError, "stale record"):
            self.verify(changed)
        changed = deepcopy(data)
        changed["schema"] = 1
        with self.assertRaisesRegex(ValueError, "unknown conformance record schema"):
            self.verify(changed)

    def test_found_fixture_is_not_automatically_verified(self):
        data, calls = self.record()
        self.assertEqual(calls, [(ROOT, ["roc", "test", ROWS[0]["fixture"]], 120)])
        self.assertEqual([row["status"] for row in data["packages"]],
                         ["suite-passed", "no-dedicated-fixture", "not-run"])
        self.assertIn("suite-passed (4)", markdown(data))
        self.assertIn("no-dedicated-fixture", markdown(data))
        self.verify(data)

    def test_unavailable_fixture_and_unknown_package_never_execute(self):
        data, calls = self.record({"id-beta"})
        self.assertEqual(calls, [])
        self.assertEqual(data["packages"][1]["status"], "no-dedicated-fixture")
        with self.assertRaisesRegex(ValueError, "unknown package"):
            self.record({"nonexistent"})

    def test_all_dedicated_runs_each_fixture_once_and_not_missing_ones(self):
        data, calls = self.record(None)
        self.assertEqual([args[-1] for _, args, _ in calls],
                         [ROWS[0]["fixture"], ROWS[2]["fixture"]])
        self.assertEqual([row["status"] for row in data["packages"]],
                         ["suite-passed", "no-dedicated-fixture", "suite-passed"])
        self.assertEqual(record_status(data, None), 0)
        self.assertEqual(record_status(data, {"id-alpha", "id-beta"}), 1)
        self.assertEqual(record_status({"packages": [data["packages"][1]]}, None), 1)
        data["packages"][2]["status"] = "failed"
        self.assertEqual(record_status(data, None), 1)

    def test_cli_keeps_all_dedicated_mutually_exclusive_from_named_packages(self):
        data, _ = self.record(None)
        with patch.object(sys, "argv", ["recorder", "record", "--all-dedicated",
                                       "--format", "json"]), \
             patch("roc_package_conformance.generate", return_value=data) as capture, \
             redirect_stdout(StringIO()) as output:
            self.assertEqual(main(), 0)
            self.assertIn("no-dedicated-fixture", output.getvalue())
            capture.assert_called_once_with(Path(__file__).resolve().parents[1], None)
        for flags in ([], ["--package", "id-alpha", "--all-dedicated"]):
            with self.subTest(flags=flags), patch.object(sys, "argv", ["recorder", "record", *flags]), \
                 redirect_stderr(StringIO()), self.assertRaises(SystemExit) as raised:
                main()
            self.assertEqual(raised.exception.code, 2)

    def test_required_package_must_have_a_passing_witness(self):
        partial, _ = self.record()
        self.verify(partial, required=["id-alpha"])
        for name, status in [("id-beta", "no-dedicated-fixture"), ("id-gamma", "not-run")]:
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, status):
                self.verify(partial, required=["id-alpha", name])
        with self.assertRaisesRegex(ValueError, "unknown required package"):
            self.verify(partial, required=["id-unknown"])
        failed, _ = self.record(simulated=lambda: completed(1))
        with self.assertRaisesRegex(ValueError, "recorded failed"):
            self.verify(failed, required=["id-alpha"])

    def test_check_cli_accepts_repeated_required_packages_without_running_tests(self):
        data, _ = self.record(None)
        evidence = self.evidence_file("evidence.json", json.dumps(data))
        for required, status in [(["id-alpha", "id-gamma"], 0), (["id-alpha", "id-beta"], 2)]:
            flags = [flag for name in required for flag in ("--require-passed", name)]
            with (
                self.subTest(required=required),
                patch.object(sys, "argv", ["recorder", "check", evidence, *flags]),
                patch("roc_package_conformance.identity", return_value=SOURCE),
                patch("roc_package_conformance.base_rows", return_value=iter(ROWS)),
                patch("roc_package_conformance.generate") as capture,
                redirect_stdout(StringIO()),
                redirect_stderr(StringIO()),
            ):
                self.assertEqual(main(), status)
                capture.assert_not_called()

    def test_render_cli_requires_named_passes_before_printing_any_table(self):
        data, _ = self.record({"id-alpha"})
        evidence = self.evidence_file("evidence.json", json.dumps(data))
        for required, expected, error in [
            ([], 0, ""),
            (["id-alpha"], 0, ""),
            (["id-alpha", "id-gamma"], 2, "recorded not-run"),
            (["id-beta"], 2, "recorded no-dedicated-fixture"),
            (["id-unlisted"], 2, "unknown required package"),
        ]:
            flags = [flag for name in required for flag in ("--require-passed", name)]
            with (
                self.subTest(required=required),
                patch.object(sys, "argv", ["recorder", "render", evidence, *flags]),
                patch("roc_package_conformance.identity", return_value=SOURCE),
                patch("roc_package_conformance.base_rows", return_value=iter(ROWS)),
                patch("roc_package_conformance.generate") as capture,
                redirect_stdout(StringIO()) as output,
                redirect_stderr(StringIO()) as errors,
            ):
                self.assertEqual(main(), expected)
                capture.assert_not_called()
                if expected:
                    self.assertEqual(output.getvalue(), "")
                    self.assertIn(error, errors.getvalue())
                else:
                    self.assertIn("suite-passed (4)", output.getvalue())
                    self.assertEqual(errors.getvalue(), "")

    def test_check_and_render_refuse_ambiguous_evidence_before_verifying(self):
        invalid = [
            ('{"schema": 1, "schema": 1}', "duplicate conformance record field: schema"),
            ('{"packages": [{"status": "failed", "status": "suite-passed"}]}',
             "duplicate conformance record field: status"),
            ('{"packages": [{"aggregate_tests": NaN}]}', "non-finite conformance record value: NaN"),
        ]
        for action in ("check", "render"):
            for raw, diagnostic in invalid:
                evidence = self.evidence_file("evidence.json", raw)
                with (
                    self.subTest(action=action, diagnostic=diagnostic),
                    patch.object(sys, "argv", ["recorder", action, evidence]),
                    patch("roc_package_conformance.identity") as source,
                    redirect_stdout(StringIO()) as output,
                    redirect_stderr(StringIO()) as errors,
                ):
                    self.assertEqual(main(), 2)
                    self.assertEqual(output.getvalue(), "")
                    self.assertIn(diagnostic, errors.getvalue())
                    source.assert_not_called()

    def test_cli_reports_deep_evidence_without_traceback(self):
        # JSON decoder nesting limits vary by interpreter. Exercise its
        # refusal path directly instead of guessing at a portable threshold.
        with TemporaryDirectory() as tmp:
            receipt = Path(tmp) / "receipt.json"
            receipt.write_bytes(b"[]")
            for action in ("check", "render", "combine"):
                with (
                    self.subTest(action=action),
                    patch("roc_package_conformance.json.loads", side_effect=RecursionError),
                    patch("roc_package_conformance.identity") as source,
                    redirect_stdout(StringIO()) as output,
                    redirect_stderr(StringIO()) as errors,
                ):
                    self.assertEqual(main([action, str(receipt)]), 2)
                    self.assertEqual(output.getvalue(), "")
                    self.assertEqual(
                        errors.getvalue().strip(),
                        f"{str(receipt)!r}: conformance JSON evidence is nested too deeply",
                    )
                    source.assert_not_called()

    def test_combine_names_the_unreadable_evidence_input(self):
        data, _ = self.record()
        with TemporaryDirectory() as tmp:
            first = Path(tmp) / "good evidence.json"
            second = Path(tmp) / "damaged evidence.json"
            first.write_text(json.dumps(data), encoding="utf-8")
            second.write_text("{", encoding="utf-8")
            with (
                patch("roc_package_conformance.identity", return_value=SOURCE),
                patch("roc_package_conformance.base_rows", side_effect=lambda _: iter(ROWS)),
                patch("roc_package_conformance.generate") as capture,
                redirect_stdout(StringIO()) as output,
                redirect_stderr(StringIO()) as errors,
            ):
                self.assertEqual(main(["combine", str(first), str(second)]), 2)
            capture.assert_not_called()
            self.assertEqual(output.getvalue(), "")
            self.assertTrue(errors.getvalue().startswith(f"{str(second)!r}: "))
            self.assertNotIn(first.name, errors.getvalue())

    def test_check_requires_exact_record_and_nullable_package_fields(self):
        data, _ = self.record()
        changed = deepcopy(data)
        changed["unverified_total"] = 9000
        with self.assertRaisesRegex(ValueError, "unexpected conformance record fields"):
            self.verify(changed)
        for field in ("fixture", "aggregate_tests"):
            changed = deepcopy(data)
            del changed["packages"][1][field]  # Both keys exist even when their values are null.
            with self.subTest(missing=field), self.assertRaisesRegex(
                ValueError, "unexpected conformance package fields"
            ):
                self.verify(changed)
        changed = deepcopy(data)
        changed["packages"][0]["extra"] = "not part of the witness schema"
        with self.assertRaisesRegex(ValueError, "unexpected conformance package fields"):
            self.verify(changed)
        self.verify(data)

    def test_timeout_is_a_failure_not_zero_test_pass(self):
        def timeout():
            raise subprocess.TimeoutExpired(["roc"], 120)

        data, _ = self.record(simulated=timeout)
        self.assertEqual(data["packages"][0]["status"], "failed")
        self.assertIsNone(data["packages"][0]["aggregate_tests"])

    def test_changed_revision_and_compiler_are_stale(self):
        data, _ = self.record()
        for override in [{"revision": "b" * 40}, {"roc": "another-compiler"}]:
            with self.subTest(override=override):
                with self.assertRaisesRegex(ValueError, "stale record"):
                    self.verify(data, source=SOURCE | override)

    def test_changed_export_or_missing_package_is_stale(self):
        data, _ = self.record()
        updated = deepcopy(ROWS)
        updated[0]["modules"] = ["Renamed"]
        with self.assertRaisesRegex(ValueError, "surface differs"):
            self.verify(data, rows=updated)
        with self.assertRaisesRegex(ValueError, "inventory differs"):
            self.verify(data, rows=ROWS[:-1])

    def combine_records(self, records):
        with patch("roc_package_conformance.identity", return_value=SOURCE), \
             patch("roc_package_conformance.base_rows", side_effect=lambda _: iter(ROWS)), \
             patch("roc_package_conformance.generate") as capture:
            result = combine(ROOT, records)
            capture.assert_not_called()
            return result

    def test_combine_disjoint_captures_without_changing_inputs(self):
        alpha, _ = self.record()
        gamma, _ = self.record({"id-gamma"}, simulated=lambda: completed(1, "failed"))
        original = deepcopy([alpha, gamma])
        combined = self.combine_records([alpha, gamma])
        self.assertEqual(combined, self.combine_records([gamma, alpha, alpha]))
        self.assertEqual([row["status"] for row in combined["packages"]],
                         ["suite-passed", "no-dedicated-fixture", "failed"])
        self.assertEqual([alpha, gamma], original)
        self.verify(combined, required=["id-alpha"])

    def test_combine_cli_requires_final_union_pass_before_stdout(self):
        alpha, _ = self.record({"id-alpha"})
        gamma, _ = self.record({"id-gamma"})
        records = [self.evidence_file(name, json.dumps(record))
                   for name, record in (("alpha.json", alpha), ("gamma.json", gamma))]
        cases = [
            (["id-alpha", "id-gamma"], 0, ""),
            (["id-alpha", "id-beta"], 2, "recorded no-dedicated-fixture"),
            (["id-unlisted"], 2, "unknown required package"),
        ]
        for required, status, diagnostic in cases:
            flags = [flag for name in required for flag in ("--require-passed", name)]
            with (
                self.subTest(required=required),
                patch.object(sys, "argv", ["recorder", "combine", *records, *flags]),
                patch("roc_package_conformance.identity", return_value=SOURCE),
                patch("roc_package_conformance.base_rows", side_effect=lambda root: iter(ROWS)),
                patch("roc_package_conformance.generate") as capture,
                redirect_stdout(StringIO()) as output,
                redirect_stderr(StringIO()) as errors,
            ):
                self.assertEqual(main(), status)
                capture.assert_not_called()
                if status:
                    self.assertEqual(output.getvalue(), "")
                    self.assertIn(diagnostic, errors.getvalue())
                else:
                    witness = json.loads(output.getvalue())
                    self.assertEqual([row["aggregate_tests"] for row in witness["packages"]], [4, None, 4])
                    self.assertEqual(errors.getvalue(), "")

    def test_combine_rejects_conflicting_results_and_stale_inputs(self):
        first, _ = self.record()
        for result in (completed(1), completed(stdout="All (3) tests passed in 1 ms.")):
            with redirect_stderr(StringIO()):
                second, _ = self.record(simulated=lambda: result)
            for order in ([first, second], [second, first]):
                with self.assertRaisesRegex(ValueError, "id-alpha: conflicting"):
                    self.combine_records(order)
        with self.assertRaisesRegex(ValueError, "stale record"):
            self.combine_records([first, {**first, "roc": "stale"}])

    def test_a_pass_cannot_lack_positive_counts_or_a_fixture(self):
        data, _ = self.record()
        for value in (None, 0, True, "4"):
            data["packages"][0]["aggregate_tests"] = value
            with self.assertRaisesRegex(ValueError, "positive aggregate test count"):
                self.verify(data)
        data, _ = self.record()
        data["packages"][1]["status"] = "suite-passed"
        data["packages"][1]["aggregate_tests"] = 9
        with self.assertRaisesRegex(ValueError, "dedicated fixture"):
            self.verify(data)

    def test_reader_names_nonregular_input_and_accepts_regular_file_symlinks(self):
        data, _ = self.record()
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            record = root / "evidence.json"
            record.write_text(json.dumps(data), encoding="utf-8")
            good = root / "linked evidence.json"
            good.symlink_to(record)
            self.assertEqual(read_record(good), data)
            bad = root / "not a receipt"
            bad.symlink_to(root, target_is_directory=True)
            for path in (root, bad):
                with self.subTest(path=path), redirect_stdout(StringIO()) as output, \
                     redirect_stderr(StringIO()) as errors:
                    self.assertEqual(main(["check", str(path)]), 2)
                    self.assertEqual(output.getvalue(), "")
                    self.assertEqual(errors.getvalue().strip(),
                                     f"{str(path)!r}: conformance JSON evidence must be a regular file")

    def test_reader_and_writer_share_the_inclusive_byte_limit(self):
        data, _ = self.record()
        expected = json.dumps(data, indent=2) + "\n"
        limit = len(expected.encode("utf-8"))
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "receipt.json"
            with patch("roc_package_conformance.MAX_RECORD_BYTES", limit):
                exact = StringIO()
                with redirect_stdout(exact):
                    emit_json(data)
                self.assertEqual(exact.getvalue(), expected)
                path.write_bytes(expected.encode("utf-8"))
                self.assertEqual(read_record(path), data)
                path.write_bytes(expected.encode("utf-8") + b" ")
                with self.assertRaisesRegex(ValueError, "exceeds the byte limit"):
                    read_record(path)

            with patch("roc_package_conformance.MAX_RECORD_BYTES", limit - 1):
                refused = StringIO()
                with redirect_stdout(refused):
                    with self.assertRaisesRegex(ValueError, "exceeds the byte limit"):
                        emit_json(data)
                self.assertEqual(refused.getvalue(), "")

    def test_cli_3352_rejects_empty_record_paths_before_reading(self):
        for argv in (["prog", "check", ""], ["prog", "render", "  "], ["prog", "combine", ""]):
            with self.subTest(argv=argv), patch.object(sys, "argv", argv), \
                 patch("roc_package_conformance.read_record") as reader, \
                 redirect_stderr(StringIO()), self.assertRaises(SystemExit) as raised:
                main()
            self.assertEqual(raised.exception.code, 2)
            reader.assert_not_called()


    def test_require_all_reports_each_gap_and_never_reruns_suites(self):
        data, _ = self.record({"id-alpha"})
        for action in ("check", "render", "combine"):
            with (
                self.subTest(action=action),
                patch.object(sys, "argv", ["recorder", action, "receipt.json", "--require-all-passed"]),
                patch("roc_package_conformance.read_record", return_value=data),
                patch("roc_package_conformance.identity", return_value=SOURCE),
                patch("roc_package_conformance.base_rows", side_effect=lambda root: iter(ROWS)),
                patch("roc_package_conformance.generate") as capture,
                redirect_stdout(StringIO()) as output,
                redirect_stderr(StringIO()) as errors,
            ):
                self.assertEqual(main(), 2)
                self.assertEqual(output.getvalue(), "")
                self.assertIn("id-beta (no-dedicated-fixture), id-gamma (not-run)", errors.getvalue())
                capture.assert_not_called()

    def test_require_all_checks_the_combined_result_not_each_shard(self):
        a, _ = self.record({"id-alpha"})
        b, _ = self.record({"id-gamma"})
        rows = [r for r in ROWS if r["package"] != "id-beta"]
        for shard in (a, b):
            shard["packages"] = [r for r in shard["packages"] if r["package"] != "id-beta"]
        with (
            patch("roc_package_conformance.identity", return_value=SOURCE),
            patch("roc_package_conformance.base_rows", side_effect=lambda root: iter(rows)),
        ):
            combined = combine(Path("."), [a, b], require_all=True)
            self.assertEqual([r["status"] for r in combined["packages"]], ["suite-passed"] * 2)


if __name__ == "__main__":
    unittest.main()
