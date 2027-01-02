"""Test the Roc source inventory without invoking the pinned compiler."""
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

SCRIPT_DIR = str(Path(__file__).resolve().parent)
if SCRIPT_DIR not in sys.path:
    sys.path.insert(0, SCRIPT_DIR)

from roc_package_import_policy import (
    REQUIRED_ZERO_DEPENDENCY, ZERO_DEPENDENCY_KIT, inspect_packages, main,
    package_tier, required_tier_findings,
)


class PackageImportPolicy(unittest.TestCase):
    def setUp(self):
        work = TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        for name in ZERO_DEPENDENCY_KIT:
            self.write(name, "package.roc", "package [Model] {}\n")

    def write(self, name, path, source):
        target = self.root / name / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(source, encoding="utf-8")

    def test_local_imports_and_non_code_do_not_trigger(self):
        self.write("id-layout", "package.roc",
                   "## Pure, zero-dependency layout engine.\npackage [Model] {}\n")
        self.write("id-layout", "Model.roc", 'import Helper\n# import World.Key\n'
                   'example = """\nimport Fake.Api\n"""\n')
        self.write("id-layout", "Helper.roc", "")
        self.write("id-layout", "tests/Fixture.roc", "import test.SomeFixture\n")
        rows, errors = inspect_packages(self.root)
        self.assertEqual(errors, [])
        self.assertIn(("id-layout", "zero-dependency", []), rows)

    def test_an_exposed_generated_module_is_local(self):
        # id-sprites exposes Gallery, which ensure-gallery.sh generates and
        # git ignores, so a checkout has no Gallery.roc beside Sprites.roc.
        self.write("id-layout", "package.roc",
                   "## Pure, zero-dependency layout engine.\npackage [Model, Generated] {}\n")
        self.write("id-layout", "Model.roc", "import Generated\n")
        rows, errors = inspect_packages(self.root)
        self.assertEqual(errors, [])
        self.assertIn(("id-layout", "zero-dependency", []), rows)

    def test_claimed_package_cannot_import_platform(self):
        self.write("id-layout", "package.roc", "## Zero-dependency\n"
                   'package [Model] { world: "../../examples/roc-world/package.roc" }\n')
        self.write("id-layout", "Model.roc", "import world.RocCap\nimport Key\n")
        _, errors = inspect_packages(self.root)
        self.assertEqual(errors, [
            "id-layout [zero-dependency]: package.roc: package alias world",
            "id-layout [zero-dependency]: Model.roc:1: import world.RocCap",
            "id-layout [zero-dependency]: Model.roc:2: import Key",
        ])

    def test_invalid_utf8_is_a_named_violation_without_losing_the_report(self):
        self.write("id-a-broken", "package.roc", "package [Model] {}")
        (self.root / "id-a-broken/package.roc").write_bytes(b"\xff")
        self.write("id-b-broken", "package.roc", "## Zero-dependency\npackage [Model] {}\n")
        self.write("id-b-broken", "src/Bad.roc", "")
        (self.root / "id-b-broken/src/Bad.roc").write_bytes(b"\xff")
        self.write("id-b-broken", "src/Good.roc", "import world.RocCap\n")
        self.write("id-sim-sdk", "package.roc", "## Zero-dependency\npackage [Model] {}\n")
        rows, errors = inspect_packages(self.root)
        self.assertFalse(any(row[0] == "id-a-broken" for row in rows))
        self.assertIn("id-a-broken/package.roc: invalid UTF-8", errors)
        self.assertIn("id-b-broken/src/Bad.roc: invalid UTF-8", errors)
        self.assertIn("id-b-broken [zero-dependency]: src/Good.roc:1: import world.RocCap", errors)
        scan = inspect_packages
        with patch("roc_package_import_policy.inspect_packages",
                   side_effect=lambda _: scan(self.root)), \
             redirect_stdout(StringIO()) as output, redirect_stderr(StringIO()) as stderr:
            self.assertEqual(main(["--json"]), 1)
            self.assertEqual(stderr.getvalue(), "")
        self.assertEqual(json.loads(output.getvalue())["violations"], errors)

    def test_header_alias_is_visible_without_purity_claim(self):
        self.write("id-feed-reader", "main.roc",
                   'package [App] { lib: "../../examples/roc-world/package.roc" }\n')
        rows, errors = inspect_packages(self.root)
        self.assertEqual(errors, [])
        expected = ["main.roc: package alias lib (known platform path)"]
        self.assertIn(("id-feed-reader", "unclassified", expected), rows)
        self.assertEqual(package_tier("unclassified", expected), "platform")

    def test_platform_path_detected_independently_of_alias_spelling(self):
        self.write("id-demo", "package.roc", 'package [Model] { arbitrary: "../../examples/roc-web-wasm/platform.roc" }')
        rows, errors = inspect_packages(self.root)
        self.assertEqual(errors, [])
        self.assertEqual(required_tier_findings(rows, [("id-demo", "platform")]), [])
        self.write("id-demo", "package.roc", 'package [Model] { arbitrary: "../id-foundation/package.roc" }')
        rows, errors = inspect_packages(self.root)
        self.assertEqual(errors, [])
        self.assertEqual(required_tier_findings(rows, [("id-demo", "platform")]),
                         ["id-demo: expected tier platform, found external"])

    def test_documented_kit_member_cannot_disappear(self):
        (self.root / "id-sync/package.roc").unlink()
        _, errors = inspect_packages(self.root)
        self.assertIn("missing documented portable packages: id-sync", errors)

    def test_documented_kit_member_cannot_add_external_import(self):
        self.write("id-sync", "Model.roc", "import world.RocCap\n")
        _, errors = inspect_packages(self.root)
        self.assertIn("id-sync [zero-dependency]: Model.roc:1: import world.RocCap", errors)

    def test_kit_member_may_import_the_kit_base_only(self):
        self.write("id-sync", "package.roc", 'package [Model] { foundation: "../id-foundation/package.roc" }\n')
        self.write("id-sync", "Model.roc", "import foundation.Sat\n")
        _, errors = inspect_packages(self.root)
        self.assertEqual([e for e in errors if e.startswith("id-sync")], [])
        self.write("id-sync", "package.roc", 'package [Model] { other: "../id-other/package.roc" }\n')
        self.write("id-sync", "Model.roc", "import other.Thing\n")
        _, errors = inspect_packages(self.root)
        self.assertIn("id-sync [zero-dependency]: package.roc: package alias other", errors)

    def test_kit_base_itself_stays_strictly_zero_dependency(self):
        self.write("id-foundation", "package.roc", 'package [Model] { foundation: "../id-foundation/package.roc" }\n')
        _, errors = inspect_packages(self.root)
        self.assertIn("id-foundation [zero-dependency]: package.roc: package alias foundation", errors)

    def test_json_report_keeps_package_order_and_policy_exit_status(self):
        rows = [
            ("id-a", "unclassified", ["main.roc: package alias lib"]),
            ("id-b", "zero-dependency", []),
            ("id-sim-sdk", "zero-dependency", []),
        ]
        for findings in ([], ["id-a: diagnostic"]):
            with self.subTest(findings=findings):
                out, err = StringIO(), StringIO()
                with patch("sys.argv", ["roc_package_import_policy.py", "--json"]), \
                        patch("roc_package_import_policy.inspect_packages", return_value=(rows, findings)), \
                        redirect_stdout(out), redirect_stderr(err):
                    self.assertEqual(main(), int(bool(findings)), "JSON mode must preserve policy status")
                self.assertEqual(err.getvalue(), "")
                self.assertEqual(json.loads(out.getvalue()), {
                    "format": "id.roc-package-import-policy.v1",
                    "package_count": 3,
                    "packages": [
                        {"name": "id-a", "classification": "unclassified",
                         "tier": "external",
                         "dependencies": ["main.roc: package alias lib"]},
                        {"name": "id-b", "classification": "zero-dependency",
                         "tier": "zero-dependency", "dependencies": []},
                        {"name": "id-sim-sdk", "classification": "zero-dependency",
                         "tier": "zero-dependency", "dependencies": []},
                    ],
                    "violations": findings,
                })

    def test_package_tier_classifies_capability_tiers(self):
        self.assertEqual(package_tier("zero-dependency", []), "zero-dependency")
        # A documented pure package with a dependency is still reported in
        # its claimed tier; the dependency itself is the violation.
        self.assertEqual(
            package_tier("zero-dependency", ["Model.roc:1: import world.RocCap"]),
            "zero-dependency")
        self.assertEqual(package_tier("unclassified", []), "pure")
        self.assertEqual(
            package_tier("unclassified", ["Model.roc:1: import world.RocCap"]),
            "platform")
        self.assertEqual(
            package_tier("unclassified", ["package.roc: package alias pf"]),
            "platform")
        self.assertEqual(
            package_tier("unclassified", ["main.roc: package alias lib"]),
            "external")
        self.assertEqual(
            package_tier("unclassified", ["Model.roc:2: import Key"]),
            "external")

    def test_explicit_required_packages_fail_even_if_inventory_has_no_violations(self):
        rows = [("id-layout", "zero-dependency", []), ("id-a", "unclassified", []),
                ("id-sim-sdk", "zero-dependency", [])]
        for required, expected in [
            (["id-layout"], []),
            (["id-layout", "id-a", "id-a", "id-missing"], [
                "id-a: expected zero-dependency classification, found unclassified",
                "id-missing: required zero-dependency package is missing",
            ]),
        ]:
            args = [flag for name in required for flag in ("--require-zero-dependency", name)]
            out, err = StringIO(), StringIO()
            with (
                self.subTest(required=required),
                patch("sys.argv", ["roc_package_import_policy.py", "--json", *args]),
                patch("roc_package_import_policy.inspect_packages", return_value=(rows, [])),
                redirect_stdout(out),
                redirect_stderr(err),
            ):
                self.assertEqual(main(), int(bool(expected)))
                payload = json.loads(out.getvalue())
                self.assertEqual(payload["package_count"], 3)
                self.assertEqual(payload["violations"], expected)
                self.assertEqual(err.getvalue(), "")

    def test_repo_id_sim_sdk_is_zero_dependency_and_protected(self):
        # Oracle: id-sim-sdk in the live repository must declare zero-dependency
        # and have zero external imports; stripping either invariant fails the guard.
        packages_root = Path(__file__).resolve().parents[1] / "packages"
        rows, violations = inspect_packages(packages_root)
        self.assertEqual(violations, [])
        by_name = {name: (label, deps) for name, label, deps in rows}
        for name in REQUIRED_ZERO_DEPENDENCY:
            self.assertEqual(by_name[name], ("zero-dependency", []))

        out, err = StringIO(), StringIO()
        with redirect_stdout(out), redirect_stderr(err):
            code = main(["--json"])
        self.assertEqual(code, 0, err.getvalue())
        report = json.loads(out.getvalue())
        self.assertEqual(report["violations"], [])
        tiers = {row["name"]: row["tier"] for row in report["packages"]}
        for name in ("id-app-kit", "id-graph", "id-midway-kit"):
            self.assertEqual(tiers[name], "platform")


        # Regression oracle: removing the zero-dependency header causes inspect_packages() to classify id-sim-sdk as "unclassified".
        self.write("id-sim-sdk", "package.roc", "## Independent structures.\npackage [Sim] {}\n")
        reg_rows, reg_err = inspect_packages(self.root)
        self.assertEqual(reg_err, [])
        self.assertIn(("id-sim-sdk", "unclassified", []), reg_rows)

    def test_default_audit_rejects_absent_or_unclassified_required_sdk(self):
        for rows, message in (
            ([], "id-sim-sdk: required zero-dependency package is missing"),
            ([("id-sim-sdk", "unclassified", [])],
             "id-sim-sdk: expected zero-dependency classification, found unclassified"),
        ):
            for args in (["--json"], ["--json", "--require-zero-dependency", "id-sim-sdk"]):
                out = StringIO()
                with (
                    self.subTest(rows=rows, args=args),
                    patch("roc_package_import_policy.inspect_packages", return_value=(rows, [])),
                    redirect_stdout(out),
                ):
                    self.assertEqual(main(args), 1)
                self.assertEqual(json.loads(out.getvalue())["violations"], [message])

    def test_cli_refuses_malformed_required_names_before_inventory(self):
        for name in ("layout", "id-Layout", "id-layout ", "id-a/b", "id-", "id-a--b", "id-a_b"):
            with (
                self.subTest(name=name),
                patch("roc_package_import_policy.inspect_packages") as inspect,
                redirect_stderr(StringIO()) as err,
                self.assertRaises(SystemExit) as raised,
            ):
                main(["--json", "--require-zero-dependency", name])
            self.assertEqual(raised.exception.code, 2)
            self.assertIn("lower-kebab-case id-* package name", err.getvalue())
            inspect.assert_not_called()

    def test_required_tier_pin_fails_on_mismatch_and_missing(self):
        rows = [("id-a", "unclassified", []),
                ("id-b", "unclassified", ["Model.roc:1: import world.RocCap"]),
                ("id-sim-sdk", "zero-dependency", [])]
        self.assertEqual(
            required_tier_findings(rows, [("id-a", "pure"), ("id-b", "platform")]),
            [])
        self.assertEqual(
            required_tier_findings(rows, [("id-a", "platform"), ("id-gone", "pure")]),
            ["id-a: expected tier platform, found pure",
             "id-gone: required tier package is missing (pinned pure)"])
        out = StringIO()
        with patch("roc_package_import_policy.inspect_packages", return_value=(rows, [])), \
                redirect_stdout(out):
            self.assertEqual(
                main(["--json", "--require-tier", "id-a=pure",
                      "--require-tier", "id-b=pure"]), 1)
        self.assertEqual(json.loads(out.getvalue())["violations"],
                         ["id-b: expected tier pure, found platform"])

    def test_cli_refuses_malformed_tier_pins_before_inventory(self):
        for bad in ("id-a", "id-a=", "id-a=sideways", "layout=pure",
                    "id-a=pure=extra"):
            with self.subTest(bad=bad), \
                    patch("roc_package_import_policy.inspect_packages") as inspect, \
                    redirect_stderr(StringIO()), \
                    self.assertRaises(SystemExit) as raised:
                main(["--json", "--require-tier", bad])
            self.assertEqual(raised.exception.code, 2)
            inspect.assert_not_called()
        with redirect_stderr(StringIO()), self.assertRaises(SystemExit) as raised:
            main(["--json", "--require-tier", "id-a=pure",
                  "--require-tier", "id-a=external"])
        self.assertEqual(raised.exception.code, 2)

    def test_cli_3352_refuses_empty_require_and_abbreviated_flags(self):
        # Oracle: #3352 usage errors exit 2 before reading packages.
        for bad in (["--require-zero-dependency", ""], ["--require-zero-dependency="], ["--jso"], ["extra"]):
            with self.subTest(bad=bad), redirect_stderr(StringIO()), self.assertRaises(SystemExit) as raised:
                main(bad)
            self.assertEqual(raised.exception.code, 2)


if __name__ == "__main__":
    unittest.main()
