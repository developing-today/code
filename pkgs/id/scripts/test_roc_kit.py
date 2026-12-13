"""Exercise the command line and consume generated artifacts with the pinned compiler."""
import base64
from contextlib import ExitStack
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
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

    def build(self, *args, status=1):
        # Isolate the toolchain even when a real compiler is on the runner.
        env = dict(os.environ, PATH=str(self.root), ROC="roc", ZIG="zig")
        proc = subprocess.run([sys.executable, str(TOOL), "build", "pad", *args],
                              cwd=self.root, env=env, capture_output=True, text=True)
        self.assertEqual(proc.returncode, status, proc.stderr)
        self.assertNotIn("Traceback", proc.stderr)
        return proc.stderr

    def test_build_refusals(self):
        # Oracle: invalid invocations fail before tool lookup and preserve all inputs.
        self.cli("new", "pad", "--target", "web")
        for flags in [("--target", "unknown"), ("--target", "core"), ("--output",),
                      ("--repl",), ("--replace=yes",), ("extra",)]:
            with self.subTest(flags=flags):
                self.build(*flags, status=2)
        self.assertIn("Available hosts: web", self.build("--target", "all"))
        self.assertIn("web", self.build("--target", "stdio"))
        self.assertIn("web", self.build("--target", "program"))
        self.assertIn("--template live", self.build("--target", "room"))
        self.assertIn("output", self.build("--replace", "--output", "pad/web/main.mjs"))
        original = self.root / "saved.html"
        original.write_text("previous")
        (self.root / "linked").symlink_to(original)
        (self.root / "dangling").symlink_to(self.root / "missing")
        sources = {path: path.read_bytes() for path in (self.root / "pad").glob("*/*.roc")}
        self.assertIn("--replace", self.build("--output", "saved.html"))
        for name in ("pad/core/App.roc", "pad/core/main.roc", "pad/web/main.roc",
                     "new.roc", "linked", "dangling", "pad", "missing/file.html"):
            with self.subTest(output=name):
                error = self.build("--replace", "--output", name)
                self.assertIn("output", error)
        for path, content in sources.items():
            self.assertEqual(path.read_bytes(), content)
        self.assertFalse((self.root / "new.roc").exists())
        self.assertEqual(original.read_text(), "previous")
        self.assertTrue((self.root / "linked").is_symlink())
        self.assertFalse((self.root / "missing").exists())
        self.assertFalse((self.root / "pad/dist").exists())
        (self.root / "pad/dist").symlink_to(self.root)
        self.assertIn("output directory", self.build("--replace"))
        self.assertFalse((self.root / "pad.html").exists())

    def fake_toolchain(self):
        tag = (ROOT / "nix/roc-version").read_text().strip()
        tool = self.root / "roc"
        tool.write_text(f"""#!{sys.executable}
import os
from pathlib import Path
import sys
root = Path(__file__).parent
if sys.argv[1] == "version":
    print("Roc compiler version {tag}")
elif sys.argv[1] == "test":
    with (root / "tests").open("a") as log:
        log.write("test\\n")
elif sys.argv[1] == "build":
    host = Path.cwd().name
    output = next(a.split("=", 1)[1] for a in sys.argv if a.startswith("--output="))
    if (root / "parallel").exists():
        Path(output).write_text(str(os.getppid()))
        if host == "program":
            (root / ("ready-" + str(os.getppid()))).touch()
    else:
        Path(output).write_text(host)
    if (root / ("fail-" + host)).exists():
        sys.exit(23)
    if host == "program" and (root / "race").exists():
        (root / "out/pad.wasm").write_text("concurrent")
""")
        tool.chmod(0o755)
        for name in ("bash", "zig"):
            (self.root / name).symlink_to(tool)

    def test_build_all(self):
        # Oracle: a complete build tests the core once and publishes exactly
        # the usual host artifacts. Nothing changes on a later host failure.
        self.cli("new", "pad")
        self.fake_toolchain()
        folder = self.root / "out"
        folder.mkdir()
        (folder / "keep").write_text("unrelated")
        flags = ("--target", "all", "--output", "out")
        self.assertIn("output directory", self.build("--target", "all", "--output", "out/keep"))
        (folder / "pad.wasm").symlink_to("keep")
        self.assertIn("regular file", self.build(*flags, "--replace"))
        (folder / "pad.wasm").unlink()
        self.assertFalse((self.root / "tests").exists())
        self.build(*flags, status=0)
        self.assertEqual((self.root / "tests").read_text(), "test\n")
        self.assertEqual({p.name for p in folder.iterdir()}, {"pad", "pad.html", "pad.wasm", "keep"})
        self.assertIn("data:text/javascript", (folder / "pad.html").read_text())
        self.assertEqual((folder / "pad").read_text(), "stdio")
        self.assertEqual((folder / "pad.wasm").read_text(), "program")
        self.assertIn("--replace", self.build(*flags))
        for name in ("pad", "pad.html", "pad.wasm"):
            (folder / name).write_text("previous " + name)
        before = {p.name: p.read_bytes() for p in folder.iterdir()}
        for host in ("web", "stdio", "program"):
            with self.subTest(host=host):
                marker = self.root / ("fail-" + host)
                marker.touch()
                self.assertIn("exit 23", self.build(*flags, "--replace"))
                self.assertEqual({p.name: p.read_bytes() for p in folder.iterdir()}, before)
                marker.unlink()
        self.build(*flags, "--replace", status=0)
        self.assertEqual((folder / "keep").read_text(), "unrelated")
        self.assertEqual((folder / "pad.wasm").read_text(), "program")

    def test_build_all_concurrent_output(self):
        # Oracle: a late collision cannot overwrite another writer's file or
        # leave the previously linked outputs behind.
        self.cli("new", "pad")
        self.fake_toolchain()
        folder = self.root / "out"
        folder.mkdir()
        (self.root / "race").touch()
        self.assertIn("pad.wasm", self.build("--target", "all", "--output", "out"))
        self.assertEqual(list(folder.iterdir()), [folder / "pad.wasm"])
        self.assertEqual((folder / "pad.wasm").read_text(), "concurrent")

    @unittest.skipUnless(os.name == "posix", "directory locks require POSIX")
    def test_parallel_rebuilds(self):
        # Oracle: both compilers finish while publication is locked, then
        # all three files belong to exactly one of the competing builders.
        import fcntl
        self.cli("new", "pad")
        self.fake_toolchain()
        (self.root / "parallel").touch()
        folder = self.root / "pad/dist"
        folder.mkdir()
        names = {"pad", "pad.html", "pad.wasm"}
        for name in names:
            (folder / name).write_text("previous")
        env = dict(os.environ, PATH=str(self.root), ROC="roc", ZIG="zig")
        cmd = [sys.executable, str(TOOL), "build", "pad", "--target", "all", "--replace"]
        with ExitStack() as processes:
            fd = os.open(folder, os.O_RDONLY | os.O_DIRECTORY)
            try:
                fcntl.flock(fd, fcntl.LOCK_EX)
                jobs = [processes.enter_context(subprocess.Popen(
                    cmd, cwd=self.root, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True
                )) for _ in range(2)]
                deadline = time.monotonic() + 15
                while not all((self.root / f"ready-{job.pid}").exists() for job in jobs):
                    self.assertLess(time.monotonic(), deadline, "compilation was blocked by publication")
                    self.assertTrue(all(job.poll() is None for job in jobs))
                    time.sleep(0.02)
                for name in names:
                    self.assertEqual((folder / name).read_text(), "previous")
            finally:
                os.close(fd)
            for job in jobs:
                _, error = job.communicate(timeout=15)
                self.assertEqual(job.returncode, 0, error)
        self.assertEqual({p.name for p in folder.iterdir()}, names)
        winner = (folder / "pad").read_text()
        self.assertIn(winner, {str(job.pid) for job in jobs})
        self.assertEqual((folder / "pad.wasm").read_text(), winner)
        encoded = base64.b64encode(winner.encode()).decode()
        self.assertIn(f'atob("{encoded}")', (folder / "pad.html").read_text())

    def test_failed_rebuild_preserves_output(self):
        # Oracle: a partial compiler write never replaces an existing executable.
        self.cli("new", "pad", "--target", "stdio")
        self.fake_toolchain()
        (self.root / "fail-stdio").touch()
        folder = self.root / "out"
        folder.mkdir()
        output = folder / "notes"
        output.write_text("previous")
        error = self.build("--target", "stdio", "--replace", "--output", str(output))
        self.assertIn("exit 23", error)
        self.assertEqual(output.read_text(), "previous")
        self.assertEqual(list(folder.iterdir()), [output])

    def test_catalog(self):
        # Oracle: the manifests, module filenames and public test imports agree.
        rows = json.loads(self.cli("list", "--json"))
        groups = {row["package"] for row in rows}
        self.assertEqual(groups, {"id-" + n for n in
                         ("app-kit", "foundation", "interaction", "runtime", "scene", "sync", "live")})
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

    def test_live_starter(self):
        # Oracle: the app ID, title, local dependencies and browser adapter
        # all follow a fresh project, including outside the examples tree.
        self.cli("new", "rapid", "--template", "invalid", status=2)
        self.assertFalse((self.root / "rapid").exists())
        self.assertIn("--target room", self.cli("new", "rapid", "--template", "live"))
        dest = self.root / "rapid"
        self.assertIn('app_id = "rapid"', (dest / "core/App.roc").read_text())
        self.assertIn("<title>Rapid</title>", (dest / "web/index.html").read_text())
        for name in ("live.css", "live.mjs", "river.mjs"):
            self.assertTrue((dest / "web" / name).is_file())
        self.roc(dest, "core/main.roc")
        self.cli("new", "clock", "--target", "core", "--template", "live")
        self.assertFalse((self.root / "clock/web").exists())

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
        self.assertEqual(len(manifests), 8)
        for manifest in manifests:
            with self.subTest(package=manifest.parent.parent.name):
                self.roc(moved, str(manifest.relative_to(moved)))


if __name__ == "__main__":
    unittest.main()
