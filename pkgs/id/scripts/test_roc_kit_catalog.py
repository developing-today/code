"""Exercise discovery through the same CLI that app developers use."""
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import tomllib
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
SCRIPT_DIR = str(Path(__file__).resolve().parent)
if SCRIPT_DIR not in sys.path:
    sys.path.insert(0, SCRIPT_DIR)
TOOL = ROOT / "scripts/roc-kit.py"

from roc_kit_catalog import (
    MATRIX_HOSTS, _inspect_roc_support, conformance_record, fixture_package_aliases,
    host_compatibility_matrix, manifest_exports, package_alias, package_inventory,
)


class Catalog(unittest.TestCase):
    def search(self, *args, status=0):
        result = subprocess.run([sys.executable, str(TOOL), "list", *args],
                                text=True, capture_output=True)
        self.assertEqual(result.returncode, status, result.stderr)
        return result

    def test_solo_points_uses_the_existing_result_vocabulary(self):
        # Oracle: the published Trio Drop guest still emits a score after SDK migration.
        support = _inspect_roc_support(ROOT / "apps/trio-drop", {})
        self.assertTrue(support["has_app_result"])
        self.assertEqual(support["result_kind"], "score")

    def test_pause_next_tick_requires_command_or_tick_loop(self):
        # Oracle: only a live TickLoop reference or an unescaped "next_tick" command
        # paired with pause/paused counts as pause+next_tick support; fields like
        # next_tick_assisted, local variables, comments, and escaped prose do not.
        cases = (
            ("assisted_field", "paused : Bool,\nnext_tick_assisted: Bool.False,\n", False),
            ("escaped_assisted_json", '"\\"paused\\":false"\n"\\"next_tick_assisted\\":false"\n', False),
            ("local_next_tick", "paused: Bool.False,\nnext_tick = m.tick + 1\n", False),
            ("local_next_ticks", "paused: Bool.False,\nnext_ticks = m.ticks + 1\n", False),
            ("commented_command", '# if cmd == "next_tick" { m }\npaused : Bool,\n', False),
            ("commented_tick_loop", "# TickLoop.step_next_tick(m.loop)\n", False),
            ("command_prefix_only", 'if cmd == "next_tick_extra" { m }\npaused : Bool,\n', False),
            ("escaped_prose", 'notice = "Use \\"next_tick\\" when paused"\n', False),
            ("escaped_leading_quote", 'notice = "prefix \\"next_tick" paused\n', False),
            ("command_suffix_only", 'if cmd == "foo_next_tick" { m }\npaused : Bool,\n', False),
            ("hash_in_string_before_command", 'render = |paused| if paused { ("#fff", "next_tick") } else { ("#000", "idle") }\n', True),
            ("no_pause_word", 'if cmd == "next_tick" { step(m) }\n', False),
            ("substring_pause_only", 'if cmd == "next_tick" { step(m) }\nunpaused = Bool.True\n', False),
            ("command_and_paused_prefix", 'if cmd == "next_tick" { step(m) }\npaused_at = 0\n', False),
            ("command_and_pause", 'if cmd == "next_tick" { step(m) } else if cmd == "pause" { m }\n', True),
            ("command_and_paused", 'if cmd == "next_tick" { step(m) }\npaused : Bool,\n', True),
            ("tick_loop_live", "loop: TickLoop.start(seed, Bool.False)\n", True),
            ("prefixed_tick_loop_only", "loop: MyTickLoop.start(seed)\n", False),
        )
        with TemporaryDirectory() as temp:
            for name, source, expected in cases:
                with self.subTest(case=name):
                    app_dir = Path(temp) / name
                    (app_dir / "game").mkdir(parents=True)
                    (app_dir / "game" / "Game.roc").write_text(source, encoding="utf-8")
                    support = _inspect_roc_support(app_dir, {})
                    self.assertEqual(support["has_pause_next_tick"], expected, name)

        for false_pos in (
            "bloodline-ascent", "cart-runner", "chain-blobs", "echo-spire",
            "pacifism", "rogue-fov-dungeon", "sonar-hunt", "tempest-tunnel",
        ):
            with self.subTest(app=false_pos):
                self.assertFalse(_inspect_roc_support(ROOT / "apps" / false_pos, {})["has_pause_next_tick"])
        for true_pos in ("asteroids", "defender-scroll"):
            with self.subTest(app=true_pos):
                self.assertTrue(_inspect_roc_support(ROOT / "apps" / true_pos, {})["has_pause_next_tick"])

    def test_qualified_members(self):
        # Oracle: each spelling reaches the same package and only the requested method.
        for query in ("History.undo", "runtime.History.undo", "id-runtime.History.undo", "Runtime UNDO"):
            output = self.search(query).stdout
            self.assertIn("import runtime.History", output)
            self.assertIn("undo : ", output)
            self.assertNotIn("redo : ", output)
        rows = json.loads(self.search("--json", "kit.Panel.records").stdout)
        self.assertEqual([row["package"] for row in rows], ["id-app-kit"])
        self.assertTrue(rows[0]["bundled"])
        self.assertIn("text : Data -> Str", rows[0]["signatures"])

    def test_unannotated_members_are_listed_by_their_parameters(self):
        # Oracle: open-record kit functions cannot carry annotations, yet they
        # are public, and a qualified query names exactly one of them.
        output = self.search("Commands.dispatch").stdout
        self.assertIn("dispatch = |model, raw, limit, help_message, steps|", output)
        self.assertNotIn("dispatch_rows = ", output)
        rows = json.loads(self.search("--all", "--json", "--package", "id-midway-kit", "Inspect").stdout)
        self.assertIn("stdio_full = |game, app_id|", rows[0]["signatures"])

    def test_summary_is_the_first_sentence_across_wrapped_lines(self):
        rows = json.loads(self.search("--all", "--json", "--package", "id-midway-kit", "Inspect").stdout)
        summary = rows[0]["summary"]
        self.assertTrue(summary.startswith("The stdio adapter every Midway game's"))
        self.assertTrue(summary.endswith("instead of its board."))

    def test_multiline_signature_keeps_return_type_and_is_searchable(self):
        expected = (
            "decode_page : GraphQuery(row), U64, GraphPage -> Try(PageResult(row), "
            "[CursorMismatch, InvertedPage, StalledPage, TooManyFrames, InvalidRow])"
        )
        rows = json.loads(self.search("--all", "--json", "Graph.decode_page").stdout)
        graph = next(row for row in rows if row["package"] == "id-graph")
        self.assertIn(expected, graph["signatures"])
        output = self.search("--all", "Graph.decode_page CursorMismatch").stdout
        self.assertIn(expected, output)
        self.assertNotIn("decode_page = ", output)

    def test_json_can_opt_into_narrow_signatures_without_changing_default(self):
        complete = json.loads(self.search("--json", "History.undo").stdout)
        filtered = json.loads(self.search("--json", "--matched-signatures", "History.undo").stdout)
        self.assertEqual(len(complete), 1)
        self.assertEqual(len(filtered), 1)
        self.assertTrue(any(sig.startswith("redo : ") for sig in complete[0]["signatures"]))
        self.assertEqual(filtered[0], dict(complete[0], signatures=[
            sig for sig in complete[0]["signatures"] if sig.startswith("undo : ")
        ]))
        self.assertEqual(len(filtered[0]["signatures"]), 1)
        module = self.search("--json", "--matched-signatures", "runtime.History").stdout
        self.assertEqual(json.loads(module), json.loads(self.search("--json", "runtime.History").stdout))
        terms = ("Graph.decode_page", "CursorMismatch")
        graph = json.loads(self.search("--all", "--json", "--matched-signatures", *terms).stdout)
        full_graph = json.loads(self.search("--all", "--json", *terms).stdout)
        text_members = [line.strip() for line in self.search("--all", *terms).stdout.splitlines()
                        if line.startswith("    ")]
        self.assertEqual(len(graph), 1)
        # Prefix matching intentionally finds decode_page and its relatives.
        self.assertEqual(graph[0]["signatures"], text_members)
        self.assertLess(len(text_members), len(full_graph[0]["signatures"]))
        self.assertTrue(any(line.startswith("decode_page :") and "CursorMismatch" in line
                            for line in text_members))

    def test_generic_and_nongeneric_record_backed_modules_are_searchable(self):
        for module, method in (("SparseSet", "ordered_page"), ("Fixed", "round_int_even")):
            with self.subTest(module=module, method=method):
                rows = json.loads(self.search("--all", "--json", "--matched-signatures",
                                              f"id-sim-sdk.{module}.{method}").stdout)
                self.assertEqual([(row["package"], row["module"]) for row in rows],
                                 [("id-sim-sdk", module)])
                self.assertTrue(any(sig.startswith(f"{method} : ") for sig in rows[0]["signatures"]))

    def test_exact_package_scope_respects_portable_discovery(self):
        # Qualify the member: an unqualified "undo" can also match helpers
        # such as can_undo or can_redo elsewhere in the History module.
        rows = json.loads(self.search("--package", "id-runtime", "--json",
                                      "--matched-signatures", "History.undo").stdout)
        self.assertEqual([(row["package"], row["module"]) for row in rows],
                         [("id-runtime", "History")])
        self.assertEqual(rows[0]["signatures"], ["undo : State -> State"])
        self.assertEqual(json.loads(self.search("--package", "id-sim-sdk", "--json",
                                               "DenseGrid", status=1).stdout), [])
        sdk = json.loads(self.search("--all", "--package", "id-sim-sdk", "--json",
                                     "DenseGrid").stdout)
        self.assertEqual({row["package"] for row in sdk}, {"id-sim-sdk"})
        self.assertTrue(all(not row["bundled"] for row in sdk))
        self.assertEqual(json.loads(self.search("--all", "--package", "id-sim", "--json",
                                               status=1).stdout), [])

    def test_package_misses_explain_scope_without_changing_json(self):
        for package, query, diagnostic in (
            ("id-sim-sdk", "DenseGrid", "is source only. Use --all"),
            ("id-runtim", "History", "Unknown Roc package 'id-runtim'. Try 'id-runtime'"),
            ("id-runtime", "unknown-signature", "in 'id-runtime'"),
        ):
            with self.subTest(package=package):
                result = self.search("--json", "--package", package, query, status=1)
                self.assertEqual(json.loads(result.stdout), [])
                self.assertIn(diagnostic, result.stderr)
                if package == "id-runtime":
                    self.assertNotIn("--all", result.stderr)

    def test_repository_scope(self):
        # Oracle: a legacy module is discoverable only by explicit opt-in.
        self.search("Qr.to_svg", status=1)
        rows = json.loads(self.search("--all", "--json").stdout)
        by_key = {(row["package"], row["module"]): row for row in rows}
        self.assertEqual(len(rows), len(by_key))
        qr = by_key["id-qr", "Qr"]
        self.assertFalse(qr["bundled"])
        self.assertTrue(any(sig.startswith("to_svg :") for sig in qr["signatures"]))
        self.assertFalse(any(sig.startswith("format_bits :") for sig in qr["signatures"]))
        self.assertEqual(by_key["id-feed-reader", "App"]["path"], "packages/id-feed-reader/package.roc")
        self.assertIn(("id-runtime", "Agenda"), by_key)
        self.assertIn(("id-calendar-recurrence", "Agenda"), by_key)
        sprites = ROOT / "packages/id-sprites"
        if (sprites / "package.roc").is_file():
            self.assertIn(("id-sprites", "Sprites"), by_key)
            gallery = by_key["id-sprites", "Gallery"]
            if not (sprites / "Gallery.roc").exists():
                self.assertIn("ensure-gallery.sh", gallery["summary"])
                self.assertEqual(gallery["signatures"], [])
                self.assertIn("ensure-gallery.sh", self.search("--all", "sprites.Gallery").stdout)
                self.assertFalse((sprites / "Gallery.roc").exists())
        for row in rows:
            self.assertTrue((ROOT / row["path"]).is_file(), row)
        self.assertIn("source only", self.search("--all", "Qr.to_svg").stdout)

    def test_consumer_alias_discovery_ignores_comments_and_body_strings(self):
        fixture = '''# historical: "../unused/package.roc"
package [Consumer] {
    # commented: "../old/package.roc",
    public_api: "../package.roc",
    sibling: "../../../packages/other/package.roc", # alias used by the fixture
}
note = "../not-a-dependency/package.roc"
'''
        self.assertEqual(fixture_package_aliases(fixture),
                         ["../package.roc", "../../../packages/other/package.roc"])
        self.assertEqual(fixture_package_aliases('note = "../unrelated/package.roc"'), [])

    def test_manifest_exports_ignore_comments_and_preserve_order(self):
        fixture = """# package [Wrong]
package [
    Alpha, # ] is not the end
    # Fiction, Gamma,
    Beta, # package [NotAHeader]
] {}
"""
        self.assertEqual(manifest_exports(fixture, "fixture/package.roc"), ["Alpha", "Beta"])

    def test_manifest_exports_reject_duplicates_or_missing_exports(self):
        path = "fixture/package.roc"
        with self.assertRaisesRegex(ValueError, "duplicate package export 'Alpha'.*fixture/package.roc"):
            manifest_exports("package [Alpha, Alpha] {}", path)
        with self.assertRaisesRegex(ValueError, "missing package exports"):
            manifest_exports("package [# Alpha\n] {}", path)
        with self.assertRaisesRegex(ValueError, "invalid module name"):
            manifest_exports("package [alpha] {}", path)

    def test_manifest_exports_reject_empty_slots_but_preserve_trailing_comma(self):
        path = "fixture/package.roc"
        for source in ("package [,Alpha] {}", "package [Alpha,,Beta] {}",
                       "package [Alpha, # comment\n,] {}", "package [,] {}"):
            with self.subTest(source=source):
                with self.assertRaisesRegex(ValueError, "empty package export slot.*fixture/package.roc"):
                    manifest_exports(source, path)
        self.assertEqual(manifest_exports("package [Alpha, # comment\n] {}", path), ["Alpha"])

    def test_suggested_alias_uses_only_the_binding_for_the_actual_manifest(self):
        with TemporaryDirectory() as temp:
            folder = Path(temp) / "id-example"
            (folder / "tests").mkdir(parents=True)
            fixture = folder / "tests/package.roc"
            fixture.write_text('''# wrong: "../package.roc"
package [Consumer] {
    other: "../package.roc",
    actual: "../main.roc",
}
# stale: "../main.roc"
''', encoding="utf-8")
            self.assertEqual(package_alias(folder / "package.roc"), "other")
            self.assertEqual(package_alias(folder / "main.roc"), "actual")
            fixture.write_text('# stale: "../package.roc"\npackage [Consumer] {}\n',
                               encoding="utf-8")
            self.assertEqual(package_alias(folder / "package.roc"), "example")

    def test_suggested_alias_resolves_equivalent_relative_spelling(self):
        with TemporaryDirectory() as temp:
            root = Path(temp)
            folder = root / "id-example"
            (folder / "tests").mkdir(parents=True)
            sibling = root / "id-sibling"
            sibling.mkdir()
            (sibling / "package.roc").write_text("package [Other] {}", encoding="utf-8")
            entry = folder / "package.roc"
            entry.write_text("package [Example] {}", encoding="utf-8")
            fixture = folder / "tests/package.roc"
            fixture.write_text(
                'package [Consumer] { foreign: "../../id-sibling/package.roc", '
                'authored: ".././package.roc" }\n',
                encoding="utf-8",
            )
            self.assertEqual(package_alias(entry), "authored")

    def test_missing_consumer_filter_preserves_inventory_shape(self):
        def run(*args):
            return subprocess.run([sys.executable, str(TOOL), "packages", "--json", *args],
                                  text=True, capture_output=True)
        full = run()
        selected = run("--without-consumers")
        known = run("--package", "id-qr", "--without-consumers")
        unknown = run("--package", "id-qrr", "--without-consumers")
        self.assertEqual(full.returncode, 0, full.stderr)
        self.assertEqual(selected.returncode, 0, selected.stderr)
        self.assertEqual(json.loads(selected.stdout),
                         [row for row in json.loads(full.stdout) if not row["consumer_manifests"]])
        self.assertEqual(known.returncode, 0, known.stderr)
        self.assertEqual(json.loads(known.stdout), [])
        self.assertEqual(unknown.returncode, 1, unknown.stderr)
        self.assertEqual(json.loads(unknown.stdout), [])
        self.assertIn("Unknown Roc package", unknown.stderr)

    def test_consumer_requirement_preserves_json_and_names_missing_packages(self):
        from argparse import Namespace
        from contextlib import redirect_stderr, redirect_stdout
        from io import StringIO
        from roc_kit_catalog import show_packages

        rows = [
            {"package": "id-has", "consumer_manifests": ["packages/id-has/tests/package.roc"]},
            {"package": "id-missing", "consumer_manifests": []},
        ]
        for enabled, package, expected, status in (
            (False, None, rows, 0),
            (True, None, rows, 1),
            (True, "id-has", rows[:1], 0),
            (True, "id-missing", rows[1:], 1),
        ):
            args = Namespace(package=package, json=True, without_consumers=False,
                             consumer_manifest=None, require_consumers=enabled)
            with self.subTest(enabled=enabled, package=package), \
                 patch("roc_kit_catalog.package_inventory", return_value=rows), \
                 redirect_stdout(StringIO()) as output, redirect_stderr(StringIO()) as errors:
                self.assertEqual(show_packages(ROOT, args), status)
                self.assertEqual(json.loads(output.getvalue()), expected)
                self.assertEqual(errors.getvalue(),
                                 "No Roc consumer manifest found for: id-missing\n" if status else "")
        good = subprocess.run([sys.executable, str(TOOL), "packages", "--package", "id-qr",
                               "--require-consumers", "--json"], text=True, capture_output=True)
        self.assertEqual(good.returncode, 0, good.stderr)
        self.assertTrue(json.loads(good.stdout)[0]["consumer_manifests"])
        conflict = subprocess.run([sys.executable, str(TOOL), "packages", "--require-consumers",
                                   "--without-consumers"], text=True, capture_output=True)
        self.assertEqual(conflict.returncode, 2, conflict.stderr)

    def test_conformance_record_lists_surface_claim_and_witness_or_gap(self):
        rows = [
            {"package": "id-has", "modules": ["Alpha", "Beta"],
             "import_policy": "zero-dependency", "import_tier": "zero-dependency",
             "consumer_manifests": ["packages/id-has/tests/package.roc"],
             "has_consumer_example": True, "test_gap": False},
            {"package": "id-gap", "modules": ["Gamma"],
             "import_policy": "unclassified", "import_tier": "external", "consumer_manifests": [],
             "has_consumer_example": False, "test_gap": True},
        ]
        record = conformance_record(rows)
        self.assertIn("Packages: 2 | witnessed: 1 | gaps: 1", record)
        self.assertIn("| `id-has` | Alpha, Beta | zero-dependency | zero-dependency | "
                      "`packages/id-has/tests/package.roc`; "
                      "`packages/id-has/tests/Consumer.roc` |", record)
        self.assertIn("| `id-gap` | Gamma | unclassified | external | **GAP — no witness** |",
                      record)
        live = subprocess.run([sys.executable, str(TOOL), "packages", "--conformance"],
                              text=True, capture_output=True)
        self.assertEqual(live.returncode, 0, live.stderr)
        self.assertIn("# Roc package conformance record", live.stdout)
        self.assertIn("| Package | Surface (exported modules) |", live.stdout)
        conflict = subprocess.run(
            [sys.executable, str(TOOL), "packages", "--conformance", "--json"],
            text=True, capture_output=True)
        self.assertEqual(conflict.returncode, 2, conflict.stderr)

    def test_consumer_lookup_reuses_inventory_shape_and_scope(self):
        fixture = "packages/id-starter-witness/package.roc"
        def run(*args):
            return subprocess.run([sys.executable, str(TOOL), "packages", "--json", *args],
                                  text=True, capture_output=True)
        full = run()
        reverse = run("--consumer-manifest", fixture)
        scoped = run("--consumer-manifest", fixture, "--package", "id-calculator")
        for result in (full, reverse, scoped):
            self.assertEqual(result.returncode, 0, result.stderr)
        expected = [row for row in json.loads(full.stdout) if fixture in row["consumer_manifests"]]
        self.assertEqual(json.loads(reverse.stdout), expected)
        self.assertEqual([row["package"] for row in json.loads(scoped.stdout)], ["id-calculator"])
        unknown_fixture = run("--consumer-manifest", "packages/missing-fixture/package.roc")
        self.assertEqual(unknown_fixture.returncode, 0, unknown_fixture.stderr)
        self.assertEqual(json.loads(unknown_fixture.stdout), [])
        for options in (("--consumer-manifest", "../package.roc"),
                        ("--consumer-manifest", fixture, "--without-consumers")):
            invalid = run(*options)
            self.assertEqual(invalid.returncode, 2, invalid.stderr)

    def test_checked_in_extraction_catalog_is_canonical_and_detects_drift(self):
        from argparse import Namespace
        from contextlib import redirect_stderr, redirect_stdout
        from io import StringIO
        from roc_kit_catalog import extraction_catalog_json, show_packages

        actual = subprocess.run([sys.executable, str(TOOL), "packages", "--check-catalog"],
                                text=True, capture_output=True)
        self.assertEqual(actual.returncode, 0, actual.stderr)
        rows = package_inventory(ROOT)
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            path = root / "packages/packages_inventory.json"
            path.parent.mkdir()
            path.write_text(extraction_catalog_json(rows), encoding="utf-8")
            args = Namespace(package=None, json=False, without_consumers=False,
                             consumer_manifest=None, require_consumers=False,
                             conformance=False, catalog_json=False, check_catalog=True)
            for observed, expected in ((rows, 0), (rows[:-1], 1), (rows + [
                    dict(rows[-1], package="id-new")], 1)):
                with (patch("roc_kit_catalog.package_inventory", return_value=observed),
                      redirect_stdout(StringIO()), redirect_stderr(StringIO())):
                    self.assertEqual(show_packages(root, args), expected)
        invalid = subprocess.run([sys.executable, str(TOOL), "packages", "--check-catalog",
                                  "--package", "id-cards"], text=True, capture_output=True)
        self.assertEqual(invalid.returncode, 2)

    def test_package_inventory_enforces_required_sdk_purity(self):
        for rows, message in (
            ([], "id-sim-sdk: required zero-dependency package is missing"),
            ([("id-sim-sdk", "unclassified", [])],
             "id-sim-sdk: expected zero-dependency classification, found unclassified"),
        ):
            with (
                self.subTest(rows=rows),
                patch("roc_package_import_policy.inspect_packages", return_value=(rows, [])),
                self.assertRaisesRegex(ValueError, message),
            ):
                package_inventory(ROOT)

    def test_package_inventory_lists_manifest_exports_and_consumer_locations(self):
        result = subprocess.run([sys.executable, str(TOOL), "packages", "--json"],
                                text=True, capture_output=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        inventory = json.loads(result.stdout)
        by_name = {row["package"]: row for row in inventory}
        self.assertEqual(list(by_name), sorted(by_name))
        self.assertEqual(set(by_name), {p.name for p in (ROOT / "packages").glob("id-*")
                                       if (p / "package.roc").is_file() or (p / "main.roc").is_file()})
        self.assertEqual(by_name["id-qr"]["modules"], ["Qr"])
        self.assertEqual(by_name["id-qr"]["import_policy"], "zero-dependency")
        self.assertEqual(by_name["id-qr"]["import_tier"], "zero-dependency")
        self.assertEqual(by_name["id-cards"]["import_policy"], "unclassified")
        self.assertEqual(by_name["id-cards"]["import_tier"], "external")
        self.assertIn("packages/id-qr/tests/package.roc", by_name["id-qr"]["consumer_manifests"])
        self.assertIn("packages/id-starter-witness/package.roc",
                      by_name["id-calculator"]["consumer_manifests"])
        feed = by_name["id-feed-reader"]
        self.assertEqual(feed["manifest"], "packages/id-feed-reader/package.roc")
        self.assertEqual(feed["modules"], ["App"])
        self.assertEqual(feed["import_policy"], "zero-dependency")
        self.assertEqual(feed["import_observations"], [])
        self.assertIn("packages/id-feed-reader/tests/package.roc", feed["consumer_manifests"])
        for row in inventory:
            for consumer in row["consumer_manifests"]:
                self.assertTrue((ROOT / consumer).is_file(), consumer)
            self.assertEqual(
                row["has_consumer_example"],
                (ROOT / "packages" / row["package"] / "tests"
                 / "Consumer.roc").is_file(), row["package"])
            self.assertEqual(
                row["test_gap"],
                not row["consumer_manifests"]
                and not row["has_consumer_example"], row["package"])
        self.assertTrue(by_name["id-qr"]["has_consumer_example"])
        self.assertFalse(by_name["id-qr"]["test_gap"])

    def test_scoped_inventory_keeps_row_shape_and_refuses_an_unknown_package(self):
        command = [sys.executable, str(TOOL), "packages", "--json"]
        full = subprocess.run(command, capture_output=True, text=True, check=True)
        expected = next(row for row in json.loads(full.stdout) if row["package"] == "id-feed-reader")
        scoped = subprocess.run(command + ["--package", "id-feed-reader"],
                                capture_output=True, text=True, check=True)
        self.assertEqual(json.loads(scoped.stdout), [expected])
        self.assertEqual(scoped.stderr, "")
        unknown = subprocess.run(command + ["--package", "id-feed-reade"],
                                 capture_output=True, text=True)
        self.assertEqual(unknown.returncode, 1)
        self.assertEqual(json.loads(unknown.stdout), [])
        self.assertIn("Unknown Roc package", unknown.stderr)
        self.assertIn("id-feed-reader", unknown.stderr)

    def test_host_compatibility_matrix_covers_all_manifests_and_five_hosts(self):
        # Oracle: every checked-in manifest yields explicit 5-host compatibility rows
        # without collapsing world-only apps, web-only apps, services, or receipts.
        matrix = host_compatibility_matrix(ROOT)
        self.assertEqual(matrix["schema"], "id.host-matrix/v1")
        self.assertEqual(matrix["errors"], [])
        self.assertGreaterEqual(matrix["app_count"], 286)
        by_id = {app["id"]: app for app in matrix["apps"]}

        for adapted_id in ("eights", "harbor-hex"):
            row = by_id[adapted_id]
            self.assertFalse(row["world_only"])
            self.assertEqual(row["hosts"]["web"]["status"], "supported")
            self.assertEqual(row["hosts"]["world"]["status"], "supported")
            self.assertEqual(row["hosts"]["stdio"]["status"], "supported")
            self.assertEqual(row["hosts"]["native"]["status"], "supported")
            self.assertEqual(row["hosts"]["android"]["status"], "supported")

        basalt = by_id["basalt-borough"]
        self.assertEqual(basalt["hosts"]["web"]["status"], "supported")
        self.assertEqual(basalt["hosts"]["world"]["status"], "supported")
        self.assertEqual(basalt["hosts"]["stdio"]["status"], "supported")
        self.assertEqual(basalt["hosts"]["android"]["status"], "supported")

        atlas = by_id["atlas-notes"]
        self.assertEqual(atlas["hosts"]["web"]["status"], "supported")
        self.assertEqual(atlas["hosts"]["stdio"]["status"], "supported")
        self.assertEqual(atlas["hosts"]["world"]["status"], "unsupported")
        self.assertFalse(atlas["leaderboard_eligible"])

        pool_chem = by_id["pool-chemistry"]
        self.assertNotEqual(pool_chem["leaderboard_exclusion_reason"], "pool_has_no_score")

        for completion_id in ("ant-colony-sim", "burrow", "cells", "chip8", "colony", "cloud-cobbler"):
            self.assertEqual(by_id[completion_id]["run_replay_support"]["result_kind"], "completion", completion_id)
        self.assertEqual(by_id["territory"]["run_replay_support"]["result_kind"], "match")
        self.assertEqual(by_id["eights"]["run_replay_support"]["result_kind"], "match")
        self.assertFalse(by_id["default-view"]["run_replay_support"]["has_app_result"])
        self.assertIsNone(by_id["default-view"]["run_replay_support"]["result_kind"])
        self.assertFalse(by_id["forums"]["run_replay_support"]["has_app_result"])
        self.assertIsNone(by_id["forums"]["run_replay_support"]["result_kind"])

        # Oracle: missing receipts remain unverified rather than fabricated passes,
        # and native rows count only host:native receipts (never borrowed host:roc-world receipts).
        receipts_data = tomllib.loads(
            (ROOT / "book/reference/app-receipts.toml").read_text(encoding="utf-8")
        )
        native_receipt_counts = {}
        world_receipt_counts = {}
        for receipt in receipts_data.get("receipt", []):
            app_id = receipt.get("app")
            surface = receipt.get("surface")
            if surface == "host:native":
                native_receipt_counts[app_id] = native_receipt_counts.get(app_id, 0) + 1
            elif surface == "host:roc-world":
                world_receipt_counts[app_id] = world_receipt_counts.get(app_id, 0) + 1
        self.assertTrue(world_receipt_counts, "expected checked-in host:roc-world receipts")

        saw_world_receipt_app = False
        for app in matrix["apps"]:
            self.assertEqual(set(app["hosts"]), set(MATRIX_HOSTS))
            self.assertEqual(
                app["run_replay_support"]["has_app_result"],
                app["run_replay_support"]["result_kind"] is not None,
                app["id"],
            )
            if app["hosts"]["world"]["receipt_count"] > 0:
                saw_world_receipt_app = True
            for host, entry in app["hosts"].items():
                self.assertEqual(entry["evidence_basis"], "manifest-declaration")
                if host == "native":
                    expected_native = native_receipt_counts.get(app["id"], 0)
                    self.assertEqual(entry["receipt_count"], expected_native, app["id"])
                    self.assertEqual(
                        entry["receipt_status"],
                        "historical-receipt" if expected_native else "unverified",
                        app["id"],
                    )
                elif host == "android" and entry["receipt_count"] == 0:
                    self.assertEqual(entry["receipt_status"], "unverified")
        self.assertTrue(saw_world_receipt_app, "expected at least one app with host:roc-world receipts")

    def test_native_host_does_not_borrow_roc_world_receipts(self):
        # Oracle: host:native receipt counts include only surface="host:native" rows while
        # preserving manifest-declared native host metadata derived from roc-world.
        with TemporaryDirectory() as temp:
            app_dir = Path(temp) / "demo-world"
            app_dir.mkdir()
            (app_dir / "app.toml").write_text(
                '[app]\nid = "demo-world"\nname = "Demo World"\nversion = "0.1.0"\n'
                '[program]\nkind = "roc-world"\nsource = "program/"\n'
                '[platforms]\nsupported = ["roc-world"]\n',
                encoding="utf-8",
            )
            world_only_receipts = Path(temp) / "world-only-receipts.toml"
            world_only_receipts.write_text(
                '[[receipt]]\napp = "demo-world"\nsurface = "host:roc-world"\n',
                encoding="utf-8",
            )
            matrix = host_compatibility_matrix(
                ROOT, project=app_dir, receipts_path=world_only_receipts
            )
            self.assertEqual(matrix["errors"], [])
            hosts = matrix["apps"][0]["hosts"]
            self.assertEqual(hosts["world"]["receipt_count"], 1)
            self.assertEqual(hosts["world"]["receipt_status"], "historical-receipt")
            self.assertTrue(hosts["native"]["declared"])
            self.assertEqual(hosts["native"]["status"], "supported")
            self.assertEqual(
                hosts["native"]["declaration_source"], "shell:id-native-shell(/id-world/1)"
            )
            self.assertEqual(hosts["native"]["transport"], "/id-world/1")
            self.assertEqual(hosts["native"]["evidence_basis"], "manifest-declaration")
            self.assertEqual(hosts["native"]["receipt_count"], 0)
            self.assertEqual(hosts["native"]["receipt_status"], "unverified")

            both_receipts = Path(temp) / "both-receipts.toml"
            both_receipts.write_text(
                '[[receipt]]\napp = "demo-world"\nsurface = "host:roc-world"\n'
                '[[receipt]]\napp = "demo-world"\nsurface = "host:native"\n',
                encoding="utf-8",
            )
            matrix_both = host_compatibility_matrix(
                ROOT, project=app_dir, receipts_path=both_receipts
            )
            self.assertEqual(matrix_both["errors"], [])
            hosts_both = matrix_both["apps"][0]["hosts"]
            self.assertEqual(hosts_both["world"]["receipt_count"], 1)
            self.assertEqual(hosts_both["world"]["receipt_status"], "historical-receipt")
            self.assertEqual(hosts_both["native"]["receipt_count"], 1)
            self.assertEqual(hosts_both["native"]["receipt_status"], "historical-receipt")

    def test_host_compatibility_matrix_excludes_only_exact_pool_ids(self):
        # Oracle: synthetic pool / super-backroom-pool manifests are excluded as pool_has_no_score,
        # while invalid manifests (empty web/cli, cli string, empty wasm_bundle, bogus platform) fail closed.
        with TemporaryDirectory() as temp:
            for app_id in ("pool", "super-backroom-pool", "pool-chemistry"):
                app_dir = Path(temp) / app_id
                app_dir.mkdir()
                (app_dir / "app.toml").write_text(
                    f'[app]\nid = "{app_id}"\nname = "{app_id}"\nversion = "0.1.0"\n'
                    '[program]\nkind = "roc-world"\nsource = "program/"\n'
                    '[interfaces.web]\nmode = "adapter"\nroute = "/' + app_id + '"\n'
                    '[platforms]\nsupported = ["roc-world", "roc-web-wasm"]\n',
                    encoding="utf-8",
                )
                matrix = host_compatibility_matrix(ROOT, project=app_dir)
                self.assertEqual(matrix["errors"], [])
                entry = matrix["apps"][0]
                if app_id in ("pool", "super-backroom-pool"):
                    self.assertFalse(entry["leaderboard_eligible"])
                    self.assertEqual(entry["leaderboard_exclusion_reason"], "pool_has_no_score")
                else:
                    self.assertNotEqual(entry["leaderboard_exclusion_reason"], "pool_has_no_score")

            bad_cases = {
                "broken-app": (
                    '[app]\nid = "broken-app"\nname = "Broken"\nversion = "0.1.0"\n'
                    '[program]\nkind = "roc-web-wasm"\nsource = "web/"\n'
                    '[platforms]\nsupported = ["roc-web-wasm"]\n'
                ),
                "bad-cli-str": (
                    '[app]\nid = "bad-cli-str"\nname = "BadCli"\nversion = "0.1.0"\n'
                    '[program]\nkind = "roc-world"\nsource = "program/"\n'
                    '[interfaces.cli]\ncommands = "evil"\n'
                    '[platforms]\nsupported = ["roc-world"]\n'
                ),
                "bad-cli-empty": (
                    '[app]\nid = "bad-cli-empty"\nname = "BadCliEmpty"\nversion = "0.1.0"\n'
                    '[program]\nkind = "roc-world"\nsource = "program/"\n'
                    '[interfaces.cli]\ncommands = []\n'
                    '[platforms]\nsupported = ["roc-world"]\n'
                ),
                "bad-wasm-empty": (
                    '[app]\nid = "bad-wasm-empty"\nname = "BadWasm"\nversion = "0.1.0"\n'
                    '[program]\nkind = "roc-world"\nsource = "program/"\n'
                    '[platforms]\nsupported = ["roc-world"]\nwasm_bundle = ""\n'
                ),
                "bad-web-empty": (
                    '[app]\nid = "bad-web-empty"\nname = "BadWeb"\nversion = "0.1.0"\n'
                    '[program]\nkind = "roc-world"\nsource = "program/"\n'
                    '[interfaces.web]\n'
                    '[platforms]\nsupported = ["roc-world"]\n'
                ),
                "bad-plat-str": (
                    '[app]\nid = "bad-plat-str"\nname = "BadPlat"\nversion = "0.1.0"\n'
                    '[program]\nkind = "roc-world"\nsource = "program/"\n'
                    '[interfaces.cli]\ncommands = ["run"]\n'
                    '[platforms]\nsupported = "roc-world"\n'
                ),
                "bad-perm-int": (
                    '[app]\nid = "bad-perm-int"\nname = "BadPermInt"\nversion = "0.1.0"\n'
                    '[program]\nkind = "roc-world"\nsource = "program/"\n'
                    '[platforms]\nsupported = ["roc-world"]\npermissions = 123\n'
                ),
                "bad-perm-str": (
                    '[app]\nid = "bad-perm-str"\nname = "BadPermStr"\nversion = "0.1.0"\n'
                    '[program]\nkind = "roc-world"\nsource = "program/"\n'
                    '[platforms]\nsupported = ["roc-world"]\npermissions = "evil"\n'
                ),
                "bad-input-false": (
                    '[app]\nid = "bad-input-false"\nname = "BadInputFalse"\nversion = "0.1.0"\n'
                    '[program]\nkind = "roc-world"\nsource = "program/"\n'
                    '[interfaces]\ninput = false\n'
                    '[platforms]\nsupported = ["roc-world"]\n'
                ),
                "bad-input-val": (
                    '[app]\nid = "bad-input-val"\nname = "BadInputVal"\nversion = "0.1.0"\n'
                    '[program]\nkind = "roc-world"\nsource = "program/"\n'
                    '[interfaces.input]\nweb = "evil"\n'
                    '[platforms]\nsupported = ["roc-world"]\n'
                ),
                "bad-cli-nul": (
                    '[app]\nid = "bad-cli-nul"\nname = "BadCliNul"\nversion = "0.1.0"\n'
                    '[program]\nkind = "roc-world"\nsource = "program/"\n'
                    '[interfaces.cli]\ncommands = ["a\\^@b"]\n'
                    '[platforms]\nsupported = ["roc-world"]\n'
                ),
                "bad-cli-nl": (
                    '[app]\nid = "bad-cli-nl"\nname = "BadCliNl"\nversion = "0.1.0"\n'
                    '[program]\nkind = "roc-world"\nsource = "program/"\n'
                    '[interfaces.cli]\ncommands = ["a\\nb"]\n'
                    '[platforms]\nsupported = ["roc-world"]\n'
                ),
                "bad-cli-129": (
                    '[app]\nid = "bad-cli-129"\nname = "BadCli129"\nversion = "0.1.0"\n'
                    '[program]\nkind = "roc-world"\nsource = "program/"\n'
                    '[interfaces.cli]\ncommands = [' + ", ".join(f'"c{i}"' for i in range(129)) + ']\n'
                    '[platforms]\nsupported = ["roc-world"]\n'
                ),
                "bad-route-nul": (
                    '[app]\nid = "bad-route-nul"\nname = "BadRouteNul"\nversion = "0.1.0"\n'
                    '[program]\nkind = "roc-world"\nsource = "program/"\n'
                    '[interfaces.web]\nmode = "adapter"\nroute = "/a\\^@b"\n'
                    '[platforms]\nsupported = ["roc-world"]\n'
                ),
                "bad-surface": (
                    '[app]\nid = "bad-surface"\nname = "BadSurface"\nversion = "0.1.0"\n'
                    '[program]\nkind = "roc-world"\nsource = "program/"\n'
                    '[platforms]\nsupported = ["roc-world"]\ndefault_surface = "bogus"\n'
                ),
                "bad-purity": (
                    '[app]\nid = "bad-purity"\nname = "BadPurity"\nversion = "0.1.0"\n'
                    '[program]\nkind = "roc-world"\nsource = "program/"\n'
                    '[platforms]\nsupported = ["roc-world"]\npurity = "bogus"\n'
                ),
                "bad-linemode": (
                    '[app]\nid = "bad-linemode"\nname = "BadLineMode"\nversion = "0.1.0"\n'
                    '[program]\nkind = "roc-world"\nsource = "program/"\n'
                    '[platforms]\nsupported = ["roc-world"]\nline_mode = "false"\n'
                ),
                "constructor": (
                    '[app]\nid = "constructor"\nname = "Reserved"\nversion = "0.1.0"\n'
                    '[program]\nkind = "roc-world"\nsource = "program/"\n'
                    '[platforms]\nsupported = ["roc-world"]\n'
                ),
                "a" * 129: (
                    '[app]\nid = "' + ("a" * 129) + '"\nname = "Long"\nversion = "0.1.0"\n'
                    '[program]\nkind = "roc-world"\nsource = "program/"\n'
                    '[platforms]\nsupported = ["roc-world"]\n'
                ),
            }
            for slug, body in bad_cases.items():
                with self.subTest(slug=slug):
                    bad_dir = Path(temp) / slug
                    bad_dir.mkdir()
                    (bad_dir / "app.toml").write_text(body, encoding="utf-8")
                    bad_matrix = host_compatibility_matrix(ROOT, project=bad_dir)
                    self.assertEqual(len(bad_matrix["errors"]), 1, bad_matrix)

    def test_typo_hint_keeps_stdout_machine_readable(self):
        # Oracle: stderr carries human hints independently of the JSON protocol.
        result = self.search("--json", "Histroy", status=1)
        self.assertEqual(json.loads(result.stdout), [])
        self.assertIn("History", result.stderr)
        self.assertIn("--all", result.stderr)


if __name__ == "__main__":
    unittest.main()
