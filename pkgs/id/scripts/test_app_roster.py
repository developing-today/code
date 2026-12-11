"""Oracles for the packaged app roster's manifest drift checks."""

from pathlib import Path
import tempfile
import unittest

from app_roster import RosterError, diff_rosters, render_roster, scan_apps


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


if __name__ == "__main__":
    unittest.main()
