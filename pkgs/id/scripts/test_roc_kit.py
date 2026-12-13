"""Exercise the command line and consume generated artifacts with the pinned compiler."""
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
TOOL = ROOT / "scripts/roc-kit.py"


class Kit(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def cli(self, *args, status=0):
        proc = subprocess.run([sys.executable, str(TOOL), *args], cwd=self.root,
                              capture_output=True, text=True)
        self.assertEqual(proc.returncode, status, proc.stderr)
        return proc.stdout

    def roc(self, directory, manifest):
        subprocess.run(["roc", "test", manifest], cwd=directory, check=True)

    def test_catalog(self):
        # Oracle: the manifests, module filenames and public test imports agree.
        rows = json.loads(self.cli("list", "--json"))
        groups = {row["package"] for row in rows}
        self.assertEqual(groups, {"id-" + n for n in
                         ("app-kit", "foundation", "interaction", "runtime", "scene", "sync")})
        for name in groups:
            folder = ROOT / "packages" / name
            actual = [r["module"] for r in rows if r["package"] == name]
            self.assertCountEqual(actual, [p.stem for p in folder.glob("[A-Z]*.roc")])
            for row in (r for r in rows if r["package"] == name):
                statement = f"import {row['alias']}.{row['module']}"
                self.assertIn(statement, (folder / "tests/Consumer.roc").read_text().splitlines())
        self.assertIn("import runtime.History", self.cli("list", "UNDO"))
        self.assertIn("Fraction", self.cli("list", "reduce"))
        self.assertEqual(self.cli("list", "no-such-function", status=1), "")

    def test_refusals(self):
        # Oracle: invalid requests and existing destinations are side-effect free.
        for args in [("new", "bad_name"), ("new", "valid", "--targ", "core"),
                     ("new", "valid", "extra"), ("new", "valid", "--target"),
                     ("bundle", "valid", "--package", "missing"), ("new", "valid", "--unknown")]:
            self.cli(*args, status=2)
            self.assertFalse(list(self.root.iterdir()))
        existing = self.root / "existing"
        existing.mkdir()
        (existing / "keep").write_text("unchanged")
        self.cli("new", "existing", status=1)
        self.cli("bundle", "existing", status=1)
        self.assertEqual((existing / "keep").read_text(), "unchanged")
        (self.root / "link").symlink_to(self.root / "absent")
        self.cli("new", "link", status=1)
        self.assertFalse((self.root / "absent").exists())

    def test_starter(self):
        # Oracle: every selected wrapper resolves its own host and the same imported core.
        for target in ("all", "web", "program", "stdio", "core"):
            name = f"pad-{target}"
            self.cli("new", name, "--target", target)
            dest = self.root / name
            expected = {"core", "web", "program", "stdio"} if target == "all" else {"core", target}
            self.assertEqual({p.name for p in dest.iterdir()}, expected)
            for manifest in dest.glob("*/main.roc"):
                for dep in re.findall(r'"([^"]+\.roc)"', manifest.read_text()):
                    self.assertTrue((manifest.parent / dep).is_file(), dep)
            self.assertIn(f'app_id = "{name}"', (dest / "core/App.roc").read_text())
            if target == "all":
                self.roc(dest, "core/main.roc")

    def test_bundle(self):
        # Oracle: an isolated consumer resolves every import after relocation.
        self.cli("bundle", "only", "--package", "sync")
        self.assertEqual([p.name for p in (self.root / "only/packages").iterdir()], ["id-sync"])
        self.assertFalse((self.root / "only/examples").exists())
        self.cli("bundle", "panel", "--package", "id-app-kit")
        self.assertTrue((self.root / "panel/packages/id-foundation/package.roc").is_file())
        self.assertTrue((self.root / "panel/examples/roc-world/Ui.roc").is_file())
        self.cli("bundle", "all")
        moved = (self.root / "all").rename(self.root / "moved")
        manifests = sorted(moved.glob("packages/*/tests/package.roc"))
        self.assertEqual(len(manifests), 6)
        for manifest in manifests:
            with self.subTest(package=manifest.parent.parent.name):
                self.roc(moved, str(manifest.relative_to(moved)))


if __name__ == "__main__":
    unittest.main()
