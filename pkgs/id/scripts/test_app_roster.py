"""Oracles for the packaged app roster's manifest drift checks."""

from contextlib import redirect_stderr, redirect_stdout
import io
import json
import os
import subprocess
from pathlib import Path
import tempfile
import unittest

from unittest.mock import patch

from app_roster import RosterError, coverage, execution_matrix, find_apps, load_receipts, main, diff_rosters, render_roster, scan_apps, scan_manifests, tracked_manifest_paths


def write_app(root: Path, folder: str, app_id: str, hosts: tuple[str, ...]) -> Path:
    app = root / folder
    app.mkdir(parents=True, exist_ok=True)
    manifest = app / "app.toml"
    hosts_toml = ", ".join(f'"{host}"' for host in hosts)
    manifest.write_text(
        f"""[app]
id = "{app_id}"
name = "{app_id}"
version = "0.1.0"

[program]
kind = "roc-world"
source = "program/"

[interfaces]

[platforms]
supported = [{hosts_toml}]
""",
        encoding="utf-8",
    )
    return manifest


class AppRosterTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.apps = Path(self.temporary.name) / "apps"
        self.apps.mkdir()

    def tearDown(self):
        self.temporary.cleanup()

    def roster(self):
        return render_roster(*scan_apps(self.apps))

    def test_revision_tracks_manifest_bytes_and_ignores_other_app_files(self):
        manifest = write_app(self.apps, "alpha", "alpha", ("roc-world",))
        original = self.roster()
        (manifest.parent / "README.md").write_text("App notes", encoding="utf-8")
        self.assertEqual(self.roster(), original)

        with manifest.open("a", encoding="utf-8") as stream:
            stream.write("# Changed manifest metadata\n")
        self.assertNotEqual(self.roster(), original)

    def test_regeneration_preserves_and_checks_specifications(self):
        # Oracle: a fresh write reproduces all four sections, a manifest
        # change leaves their bytes alone, and deleting one fails --check.
        manifest = write_app(self.apps, "alpha", "alpha", ("roc-world",))
        roster = self.apps.parent / "roster.md"
        heading = "\n\n## Canonical living specifications and CI\n"
        with (
            patch("app_roster.APPS_ROOT", self.apps),
            patch("app_roster.ROSTER_PATH", roster),
            patch("app_roster.tracked_manifest_paths", return_value=[manifest]),
            patch("app_roster.load_receipts", return_value={}),
            redirect_stdout(io.StringIO()),
            redirect_stderr(io.StringIO()),
        ):
            self.assertEqual(main(["--write"]), 0)
            table, specs = roster.read_text(encoding="utf-8").split(heading)
            self.assertIn("| `alpha` |", table)
            for link in ("roc-world/ABI.md", "roc-web-wasm/ABI.md", "WANTS_PROTOCOL.md",
                         "fleet-schedule-registry.md", "patch-series-exchange.md"):
                self.assertIn(link, specs)
            write_app(self.apps, "alpha", "alpha", ("roc-world", "roc-web-wasm"))
            self.assertEqual(main(["--write"]), 0)
            updated, regenerated = roster.read_text(encoding="utf-8").split(heading)
            self.assertNotEqual(table, updated)
            self.assertEqual(regenerated, specs)
            self.assertEqual(main(["--check"]), 0)
            roster.write_text(updated + heading + specs.split("- **Scheduled CI")[0], encoding="utf-8")
            self.assertEqual(main(["--check"]), 1)

    def test_addition_reports_the_exact_new_manifest_row(self):
        write_app(self.apps, "alpha", "alpha", ("roc-world",))
        previous = self.roster()
        write_app(self.apps, "beta", "beta", ("roc-world", "roc-web-wasm"))
        change = diff_rosters(self.roster(), previous)

        self.assertIn("+| `beta` | `program/` | roc-world, roc-web-wasm |", change)

    def test_removal_reports_the_exact_missing_manifest_row(self):
        write_app(self.apps, "alpha", "alpha", ("roc-world",))
        write_app(self.apps, "beta", "beta", ("roc-world",))
        previous = self.roster()
        (self.apps / "beta" / "app.toml").unlink()
        change = diff_rosters(self.roster(), previous)

        self.assertIn("-| `beta` | `program/` | roc-world |", change)

    def test_rename_reports_removed_and_added_ids(self):
        write_app(self.apps, "old-name", "old-name", ("roc-world",))
        previous = self.roster()
        (self.apps / "old-name").rename(self.apps / "new-name")
        write_app(self.apps, "new-name", "new-name", ("roc-world",))
        change = diff_rosters(self.roster(), previous)

        self.assertIn("-| `old-name` |", change)
        self.assertIn("+| `new-name` |", change)

    def test_duplicate_ids_fail_with_both_manifest_paths(self):
        write_app(self.apps, "alpha", "alpha", ("roc-world",))
        write_app(self.apps, "beta", "alpha", ("roc-world",))

        with self.assertRaisesRegex(RosterError, r"duplicate app.id 'alpha'.*alpha/app.toml.*beta/app.toml"):
            scan_apps(self.apps)

    def test_declared_hosts_are_not_execution_receipts(self):
        write_app(self.apps, "alpha", "alpha", ("roc-world", "roc-web-wasm"))
        rendered = self.roster()

        self.assertIn("roc-world, roc-web-wasm", rendered)
        self.assertIn("manifest declarations", rendered)
        self.assertIn("do not establish an execution receipt or surface compatibility", rendered)

    def test_find_direct_interfaces_without_a_host_declaration(self):
        path = write_app(self.apps, "notes", "notes", ())
        path.write_text('[app]\nid = "notes"\n[interfaces.web]\nmode = "direct"\n'
                        '[interfaces.cli]\ncommands = ["open"]\n', encoding="utf-8")
        second = write_app(self.apps, "viewer", "viewer", ("roc-stdio",))
        with patch("app_roster.APPS_ROOT", self.apps), patch(
            "app_roster.tracked_manifest_paths", return_value=[second, path]
        ), redirect_stdout(io.StringIO()) as output:
            self.assertEqual(main(["--find", "--interface", "web", "--interface", "cli"]), 0)
        result = json.loads(output.getvalue())
        self.assertEqual(result["schema"], "id.app-declarations/1")
        self.assertEqual(result["manifest_sha256"], scan_apps(self.apps)[1])
        self.assertEqual(result["apps"], [{"id": "notes", "hosts": [], "interfaces": ["cli", "web"]}])

    def test_find_combines_exact_filters_and_keeps_the_full_revision(self):
        path = write_app(self.apps, "alpha", "alpha", ("roc-stdio", "roc-html"))
        path.write_text(path.read_text() + "[interfaces.web]\n", encoding="utf-8")
        write_app(self.apps, "beta", "beta", ("roc-stdio",))
        rows, rev = scan_apps(self.apps)
        result = find_apps(rows, rev, ["roc-stdio", "roc-html", "roc-html"], ["web"])
        self.assertEqual([app["id"] for app in result["apps"]], ["alpha"])
        self.assertEqual(result["requires"]["hosts"], ["roc-html", "roc-stdio"])
        self.assertEqual(find_apps(rows, rev, ["roc"], [])["apps"], [])
        self.assertEqual(find_apps(rows, rev, ["roc-stdio"], ["cli"])["apps"], [])
        self.assertEqual(find_apps(rows, rev, [], []), find_apps(rows[::-1], rev, [], []))
        self.assertEqual(find_apps(rows, rev, ["unknown"], [])["manifest_sha256"], rev)

    def test_matrix_with_exact_apps_keeps_historical_scope_and_filter_diagnostics(self):
        rows = [
            {"id": "alpha", "hosts": ["web"], "interfaces": ["chat"]},
            {"id": "beta", "hosts": ["web"], "interfaces": []},
            {"id": "alpha-extra", "hosts": ["web"], "interfaces": ["chat"]},
        ]
        witness = {"app": "alpha", "surface": "host:web", "revision": "e" * 40,
                   "task": "open", "run": "https://github.com/o/r/actions/runs/7"}
        with patch("app_roster.tracked_manifest_paths"), patch(
            "app_roster.scan_manifests", return_value=(rows, "d" * 64)
        ), patch("app_roster.load_receipts", return_value={("alpha", "host:web"): [witness]}), redirect_stdout(io.StringIO()) as stream:
            self.assertEqual(main(["--matrix", "--app", "alpha", "--app", "beta",
                                   "--app", "missing", "--interface", "chat"]), 0)
        result = json.loads(stream.getvalue())
        self.assertEqual(result["schema"], "id.app-evidence/1")
        self.assertEqual(result["requires"]["app_ids"], ["alpha", "beta", "missing"])
        self.assertEqual(result["unknown_app_ids"], ["missing"])
        self.assertEqual(result["filtered_out_app_ids"], ["beta"])
        self.assertEqual(result["apps"], [{"id": "alpha", "surfaces": [
            {"surface": "host:web", "status": "historical-receipt", "receipts": [witness]},
            {"surface": "interface:chat", "status": "unverified", "receipts": []},
        ]}])

    def test_find_named_apps_distinguishes_unknown_from_filter_mismatch(self):
        rows = [
            {"id": "alpha", "hosts": ["web"], "interfaces": ["chat"]},
            {"id": "beta", "hosts": ["web"], "interfaces": []},
            {"id": "alpha-extra", "hosts": ["web"], "interfaces": ["chat"]},
        ]
        result = find_apps(rows, "manifest", ["web"], ["chat"],
                           apps=["missing", "beta", "alpha", "alpha"])
        self.assertEqual([app["id"] for app in result["apps"]], ["alpha"])
        self.assertEqual(result["requires"]["app_ids"], ["alpha", "beta", "missing"])
        self.assertEqual(result["unknown_app_ids"], ["missing"])
        self.assertEqual(result["filtered_out_app_ids"], ["beta"])
        self.assertNotIn("unknown_app_ids", find_apps(rows, "manifest", [], []))
        with self.assertRaises(RosterError):
            find_apps(rows, "manifest", [], [], apps=["alpha/extra"])
        with self.assertRaises(RosterError):
            find_apps(rows, "manifest", [], [], apps="alpha")
        with patch("app_roster.tracked_manifest_paths"), patch(
            "app_roster.scan_manifests", return_value=(rows, "d" * 64)
        ), redirect_stdout(io.StringIO()) as stream:
            self.assertEqual(main(["--find", "--app", "alpha", "--interface", "chat"]), 0)
            self.assertEqual([a["id"] for a in json.loads(stream.getvalue())["apps"]], ["alpha"])

    def test_string_requirements_are_not_character_sets(self):
        rows = [{"id": "alpha", "hosts": ["web"], "interfaces": ["chat"], "source": "x"}]
        for hosts, interfaces in (("web", []), ([], "chat"), ([1], []), (None, [])):
            with self.assertRaises(RosterError):
                find_apps(rows, "rev", hosts, interfaces)
        for bad_rows in ({"id": "alpha"}, [{"id": "alpha", "hosts": "web", "interfaces": []}],
                         [{"id": 1, "hosts": [], "interfaces": []}]):
            with self.assertRaises(RosterError):
                find_apps(bad_rows, "rev", [], [])
        with self.assertRaises(RosterError):
            render_roster([{"id": "a", "hosts": "web", "source": "x"}], "rev")
        with self.assertRaises(RosterError):
            execution_matrix({"apps": [{"id": "a", "hosts": "web", "interfaces": []}]}, {})

    def test_filters_fail_before_access_unless_valid_for_find(self):
        with patch("app_roster.tracked_manifest_paths") as tracked, redirect_stderr(io.StringIO()):
            for args in [["--write", "--host", "a"], ["--check", "--interface", "web"],
                         ["--find", "--host", " "], ["--find", "--check"]]:
                with self.assertRaises(SystemExit) as error:
                    main(args)
                self.assertEqual(error.exception.code, 2)
            tracked.assert_not_called()

    def test_malformed_interface_cannot_claim_a_match(self):
        path = write_app(self.apps, "alpha", "alpha", ())
        path.write_text(path.read_text().replace("[interfaces]", "[interfaces]\ncli = false"))
        with self.assertRaisesRegex(RosterError, "expected a table per interface"):
            scan_apps(self.apps)

    def test_matrix_does_not_infer_a_pass_between_apps_or_surface_kinds(self):
        candidates = find_apps([
            {"id": app, "hosts": ["web"], "interfaces": ["web"]}
            for app in ["alpha", "beta"]
        ], "manifest", [], [])
        result = execution_matrix(candidates, {("alpha", "host:web"): [{"task": "read"}]})
        self.assertEqual(result["schema"], "id.app-evidence/1")
        self.assertEqual(result["manifest_sha256"], "manifest")
        self.assertEqual([s["status"] for a in result["apps"] for s in a["surfaces"]],
                         ["historical-receipt", "unverified", "unverified", "unverified"])
        self.assertEqual(result["apps"][1]["surfaces"][0]["receipts"], [])

    def test_coverage_separates_surfaces_and_revisions(self):
        rows = [
            {"id": "first", "hosts": ["web", "web"], "interfaces": ["web"]},
            {"id": "second", "hosts": ["web"], "interfaces": []},
            {"id": "empty", "hosts": [], "interfaces": []},
        ]
        selected = find_apps(rows, "a" * 64, [], [])
        index = {("first", "host:web"): [{"revision": "b" * 40}, {"revision": "c" * 40}]}
        historical = coverage(selected, index)
        self.assertEqual(historical["declared_pairs"], 3)
        self.assertEqual(historical["recorded_pairs"], 1)
        self.assertEqual(historical["by_surface"]["interface:web"]["missing"], ["first"])
        self.assertEqual(historical["no_surfaces"], ["empty"])
        self.assertFalse(historical["all_pairs_recorded"])
        filtered = find_apps(rows, "a" * 64, ["web"], [])
        current = coverage(filtered, index, apps=["first"], revision="c" * 40)
        self.assertTrue(current["all_pairs_recorded"])
        self.assertEqual(current["declared_pairs"], 1)
        prior = coverage(filtered, index, revision="d" * 40)
        self.assertEqual(prior["by_surface"]["host:web"]["other_revision"], ["first"])
        self.assertEqual(prior["by_surface"]["host:web"]["missing"], ["second"])
        self.assertEqual(prior["recorded_pairs"], 0)
        self.assertFalse(prior["all_pairs_recorded"])
        unknown = coverage(filtered, index, apps=["first", "third"])
        self.assertEqual(unknown["unmatched_apps"], ["third"])
        self.assertFalse(unknown["all_pairs_recorded"])
        self.assertFalse(coverage(filtered, index, apps=["empty"])["all_pairs_recorded"])

    def test_named_coverage_distinguishes_unknown_and_filtered_without_loosening_gate(self):
        rows = [
            {"id": "first", "hosts": ["web"], "interfaces": []},
            {"id": "filtered", "hosts": ["terminal"], "interfaces": []},
            {"id": "other", "hosts": ["web"], "interfaces": []},
        ]
        revision = "d" * 40
        index = {("first", "host:web"): [{"revision": revision}]}
        with patch("app_roster.tracked_manifest_paths"), patch(
            "app_roster.scan_manifests", return_value=(rows, "a" * 64)
        ), patch("app_roster.load_receipts", return_value=index), redirect_stdout(io.StringIO()) as stream:
            status = main(["--coverage", "--require-complete", "--at-revision", revision,
                           "--host", "web", "--app", "first", "--app", "filtered", "--app", "missing"])
        self.assertEqual(status, 1)
        result = json.loads(stream.getvalue())
        self.assertEqual(result["unmatched_apps"], ["filtered", "missing"])
        self.assertEqual(result["unknown_app_ids"], ["missing"])
        self.assertEqual(result["filtered_out_app_ids"], ["filtered"])
        self.assertEqual(result["apps_matched"], 1)
        self.assertEqual(result["declared_pairs"], 1)
        self.assertEqual(result["recorded_pairs"], 1)
        self.assertFalse(result["all_pairs_recorded"])

    def test_require_complete_is_bound_to_a_revision(self):
        with patch("app_roster.tracked_manifest_paths") as tracked, redirect_stderr(io.StringIO()):
            for flags in (["--coverage", "--require-complete"], ["--check", "--app", "abc"],
                          ["--coverage", "--require-complete", "--at-revision", "a"*40],
                          ["--matrix", "--at-revision", "f" * 40],
                          ["--coverage", "--at-revision", "abc"], ["--coverage", "--app", "??"]):
                with self.assertRaises(SystemExit):
                    main(flags)
            tracked.assert_not_called()
        rows = [{"id": "first", "hosts": ["web"], "interfaces": []}]
        index = {("first", "host:web"): [{"revision": "a" * 40}]}
        with patch("app_roster.tracked_manifest_paths"), patch(
            "app_roster.scan_manifests", return_value=(rows, "d" * 64)
        ), patch("app_roster.load_receipts", return_value=index):
            for sha, status in [("a" * 40, 0), ("b" * 40, 1)]:
                with redirect_stdout(io.StringIO()) as stream:
                    rc = main(["--coverage", "--require-complete", "--app", "first", "--at-revision", sha])
                self.assertEqual(rc, status)
                self.assertEqual(json.loads(stream.getvalue())["all_pairs_recorded"], status == 0)

    def test_receipts_require_revision_run_and_scope(self):
        path = self.apps / "receipts.toml"
        receipt = ('[[receipt]]\napp="alpha"\nsurface="host:web"\ntask="read"\n'
                   'revision="' + "a" * 40 + '"\nrun="https://github.com/org/repo/actions/runs/1"\n')
        path.write_text(receipt)
        self.assertIn(("alpha", "host:web"), load_receipts(path))
        for invalid in [receipt * 2, receipt.replace("host:", ""), receipt.replace("a" * 40, "abc"),
                        receipt.replace("https:", "file:"), receipt.replace("read", " ")]:
            path.write_text(invalid)
            with self.assertRaises(RosterError):
                load_receipts(path)


    def test_large_receipt_history_preserves_order_and_rejects_only_exact_duplicates(self):
        path = self.apps / "receipts.toml"
        ids = list(range(4096, 0, -1))
        rows = [
            f'[[receipt]]\napp="alpha"\nsurface="host:web"\ntask="read"\n'
            f'revision="{"a" * 40}"\nrun="https://github.com/org/repo/actions/runs/{run}"\n'
            for run in ids
        ]
        # Same app, task and run may legitimately describe another surface.
        separate = rows[0].replace("host:web", "interface:web")
        path.write_text("".join(rows) + separate, encoding="utf-8")
        entries = load_receipts(path)
        self.assertEqual(
            [int(row["run"].rsplit("/", 1)[1]) for row in entries[("alpha", "host:web")]],
            ids,
        )
        self.assertEqual(len(entries[("alpha", "interface:web")]), 1)
        path.write_text("".join(rows) + separate + rows[-1], encoding="utf-8")
        with self.assertRaisesRegex(RosterError, r"duplicate receipt 4098$"):
            load_receipts(path)


    def test_path_arguments_accept_strings_and_refuse_malformed(self):
        # Oracle (#23460): string paths work like Path paths; malformed
        # path arguments raise RosterError, never AttributeError/TypeError.
        manifest = write_app(self.apps, "alpha", "alpha", ("roc-world",))
        self.assertEqual(scan_apps(str(self.apps)), scan_apps(self.apps))
        self.assertEqual(
            scan_manifests([str(manifest)], str(self.apps)),
            scan_manifests([manifest], self.apps),
        )
        receipts = Path(self.temporary.name) / "receipts.toml"
        receipts.write_text("receipt = []\n", encoding="utf-8")
        self.assertEqual(load_receipts(str(receipts)), {})
        for call in (
            lambda: scan_apps(123),
            lambda: scan_apps(""),
            lambda: scan_manifests(None, self.apps),
            lambda: scan_manifests("alpha/app.toml", self.apps),
            lambda: scan_manifests([123], self.apps),
            lambda: scan_manifests([], 123),
            lambda: load_receipts(123),
            lambda: load_receipts(""),
            lambda: tracked_manifest_paths(123),
            lambda: diff_rosters(123, "text"),
            lambda: diff_rosters("text", None),
        ):
            with self.assertRaises(RosterError):
                call()

    def test_surrogate_paths_and_malformed_evidence_fail_closed(self):
        # Oracle: malformed shapes raise RosterError (the only error main
        # catches), never UnicodeEncode/DecodeError, and non-list receipts
        # never mark a surface historical-receipt.
        manifest = write_app(self.apps, "alpha", "alpha", ("roc-world",))
        for call in (
            lambda: scan_manifests([manifest], str(self.apps) + "\ud800"),
            lambda: scan_apps(str(self.apps) + "\ud800"),
            lambda: load_receipts("receipts\ud800.toml"),
            lambda: render_roster(
                [{"id": "a", "source": "s", "hosts": []},
                 {"id": "a", "source": "s", "hosts": []}], "rev"),
            lambda: render_roster([{"id": "", "source": "s", "hosts": []}], "rev"),
            lambda: execution_matrix(
                {"apps": [{"id": "a", "hosts": ["h"], "interfaces": []}]},
                {("a", "host:h"): "notalist"}),
            lambda: execution_matrix(
                {"apps": [{"id": "a", "hosts": ["h"], "interfaces": []}]},
                {("a", "host:h"): ["notadict"]}),
        ):
            with self.assertRaises(RosterError):
                call()
        fake = unittest.mock.Mock(returncode=0, stdout=b"pkgs/id/apps/\xff/app.toml\0", stderr=b"")
        with patch("app_roster.subprocess.run", return_value=fake):
            with self.assertRaises(RosterError):
                tracked_manifest_paths(self.apps)


    @unittest.skipUnless(hasattr(os, "mkfifo"), "requires FIFO support")
    def test_fifo_manifest_and_receipts_fail_closed(self):
        # Boundary (#23667): reading a FIFO blocks forever; a misshapen
        # manifest/receipts path must refuse with RosterError instead.
        app = self.apps / "alpha"
        app.mkdir()
        os.mkfifo(app / "app.toml")
        with self.assertRaisesRegex(RosterError, "not a regular file"):
            scan_apps(self.apps)
        receipts = Path(self.temporary.name) / "receipts.toml"
        os.mkfifo(receipts)
        with self.assertRaisesRegex(RosterError, "not a regular file"):
            load_receipts(receipts)


    def test_render_and_scan_fail_closed_on_injection_and_escape(self):
        # Oracle (#23567): revision/cell values cannot inject Markdown,
        # a missing apps root is an error (not an empty roster), a
        # symlinked manifest cannot escape the apps root, and malformed
        # module_hash/host declarations are refused.
        for revision in ("rev\n# injected", "rev`x", "", " rev", 123):
            with self.assertRaises(RosterError):
                render_roster([], revision)
            with self.assertRaises(RosterError):
                find_apps([], revision, [], [])
        rendered = render_roster(
            [{"id": "x`y", "source": "s`rm\r#evil", "hosts": ["h|i`j\rk<l"]}], "rev"
        )
        self.assertNotIn("\r", rendered)
        self.assertIn("x\\`y", rendered)
        self.assertIn("&lt;l", rendered)
        with self.assertRaises(RosterError):
            scan_apps(self.apps / "missing")
        with self.assertRaises(RosterError):
            scan_apps(write_app(self.apps, "alpha", "alpha", ()))
        outside = Path(self.temporary.name) / "outside.toml"
        outside.write_text('[app]\nid = "beta"\n', encoding="utf-8")
        beta = self.apps / "beta"
        beta.mkdir()
        (beta / "app.toml").symlink_to(outside)
        with self.assertRaisesRegex(RosterError, "manifest resolves outside"):
            scan_apps(self.apps)
        (beta / "app.toml").unlink()
        beta.rmdir()
        manifest = self.apps / "alpha" / "app.toml"
        for body in (
            '[app]\nid = "alpha"\n[program]\nmodule_hash = "not-a-hash"\n',
            '[app]\nid = "alpha"\n[program]\nsource = 123\n',
            '[app]\nid = "alpha"\n[platforms]\nsupported = [" linux ", "linux"]\n',
            '[app]\nid = "alpha"\n[platforms]\nsupported = ["linux", "linux"]\n',
        ):
            manifest.write_text(body, encoding="utf-8")
            with self.assertRaises(RosterError):
                scan_apps(self.apps)

    def test_malformed_tables_interfaces_and_manifest_shape_fail_closed(self):
        # Boundary (#23915): non-table platforms/program must not
        # silently degrade to no hosts / not declared, interface
        # names are host-style tokens, and only immediate-child
        # app.toml manifests are packaged app declarations.
        manifest = write_app(self.apps, "alpha", "alpha", ("roc-world",))
        for body in (
            'platforms = "linux"\n[app]\nid = "alpha"\n',
            'program = "x"\n[app]\nid = "alpha"\n',
            '[app]\nid = "alpha"\n[interfaces."a b"]\n',
            '[app]\nid = "alpha"\n[interfaces."c\\nd"]\n',
        ):
            manifest.write_text(body, encoding="utf-8")
            with self.assertRaises(RosterError):
                scan_apps(self.apps)
        manifest.write_text('[app]\nid = "alpha"\n', encoding="utf-8")
        nested = self.apps / "a" / "b"
        nested.mkdir(parents=True)
        (nested / "app.toml").write_text('[app]\nid = "b"\n', encoding="utf-8")
        with self.assertRaisesRegex(RosterError, "immediate-child"):
            scan_manifests([nested / "app.toml"], self.apps)
        evil = self.apps / "alpha" / "evil.toml"
        evil.write_text('[app]\nid = "alpha"\n', encoding="utf-8")
        with self.assertRaisesRegex(RosterError, "immediate-child"):
            scan_manifests([evil], self.apps)
        rows, revision = scan_apps(self.apps)
        with self.assertRaises(RosterError):
            find_apps(rows, revision, [], ["a b"])

    def test_roster_path_and_git_env_fail_closed(self):
        # Boundary (#23965): --check/--write on a FIFO, directory, or
        # invalid-UTF-8 roster returns 1 without blocking or
        # traceback, and GIT_* env cannot redirect ls-files.
        manifest = write_app(self.apps, "alpha", "alpha", ("roc-world",))
        root = Path(self.temporary.name)
        roster = root / "roster.md"
        receipts = root / "receipts.toml"
        receipts.write_text("receipt = []\n", encoding="utf-8")
        patches = [
            patch("app_roster.APPS_ROOT", self.apps),
            patch("app_roster.ROSTER_PATH", roster),
            patch("app_roster.RECEIPTS_PATH", receipts),
            patch("app_roster.REPO_ROOT", root),
            patch("app_roster.tracked_manifest_paths", return_value=[manifest]),
        ]
        for item in patches:
            item.start()
        try:
            roster.write_bytes(b"\xff\xfe")
            with redirect_stderr(io.StringIO()):
                self.assertEqual(main(["--check"]), 1)
            roster.unlink()
            roster.mkdir()
            with redirect_stderr(io.StringIO()):
                self.assertEqual(main(["--check"]), 1)
                self.assertEqual(main(["--write"]), 1)
            roster.rmdir()
            if hasattr(os, "mkfifo"):
                os.mkfifo(roster)
                with redirect_stderr(io.StringIO()) as stderr:
                    self.assertEqual(main(["--check"]), 1)
                    self.assertIn("not a regular file", stderr.getvalue())
                    self.assertEqual(main(["--write"]), 1)
                roster.unlink()
            with redirect_stdout(io.StringIO()):
                self.assertEqual(main(["--write"]), 0)
            with redirect_stdout(io.StringIO()):
                self.assertEqual(main(["--check"]), 0)
        finally:
            for item in patches:
                item.stop()
        fake = unittest.mock.Mock(returncode=0, stdout=b"", stderr=b"")
        with patch.dict(os.environ, {"GIT_DIR": "/elsewhere/.git",
                                     "GIT_WORK_TREE": "/elsewhere",
                                     "GIT_INDEX_FILE": "/elsewhere/index",
                                     "GIT_CONFIG_COUNT": "1"}), patch(
                "app_roster.subprocess.run", return_value=fake) as run:
            self.assertEqual(tracked_manifest_paths(root), [])
        env = run.call_args.kwargs["env"]
        self.assertFalse([key for key in env if key.startswith("GIT_")])
        self.assertEqual(run.call_args.kwargs["timeout"], 60)
        # Boundary (#24153): hung git fails closed as RosterError.
        with patch("app_roster.subprocess.run",
                   side_effect=subprocess.TimeoutExpired("git", 60)):
            with self.assertRaisesRegex(RosterError, "timed out"):
                tracked_manifest_paths(root)


if __name__ == "__main__":
    unittest.main()
