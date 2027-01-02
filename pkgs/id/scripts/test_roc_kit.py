"""Exercise the command line and consume generated artifacts with the pinned compiler."""
import base64
from contextlib import ExitStack
import json
import hashlib
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
import tomllib
import unittest

ROOT = Path(__file__).resolve().parents[1]
SCRIPT_DIR = str(Path(__file__).resolve().parent)
if SCRIPT_DIR not in sys.path:
    sys.path.insert(0, SCRIPT_DIR)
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
    if ("--no-cache" in sys.argv) != (host == "stdio"):
        sys.exit(19)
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
        names = {"pad", "pad.html", "pad.wasm"}
        self.assertEqual({p.name for p in folder.iterdir()}, names | {n + ".provenance.json" for n in names} | {"keep"})
        for name in names:
            record = json.loads((folder / (name + ".provenance.json")).read_text())
            self.assertEqual(record["compiler"]["entrypoint_sha256"], hashlib.sha256((self.root / "roc").read_bytes()).hexdigest())
            self.assertEqual(record["artifact"], {"name": name, "sha256": hashlib.sha256((folder / name).read_bytes()).hexdigest()})
            self.assertEqual(record["source"]["sha256"], hashlib.sha256((self.root / "pad" / record["source"]["entry"]).read_bytes()).hexdigest())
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
        self.assertEqual({p.name for p in folder.iterdir()}, names | {n + ".provenance.json" for n in names})
        for name in names:
            record = json.loads((folder / (name + ".provenance.json")).read_text())
            self.assertEqual(record["artifact"]["sha256"], hashlib.sha256((folder / name).read_bytes()).hexdigest())
        winner = (folder / "pad").read_text()
        self.assertIn(winner, {str(job.pid) for job in jobs})
        self.assertEqual((folder / "pad.wasm").read_text(), winner)
        encoded = base64.b64encode(winner.encode()).decode()
        self.assertIn(f'atob("{encoded}")', (folder / "pad.html").read_text())

    def test_receipt_collision_refuses_before_build(self):
        self.cli("new", "pad")
        self.fake_toolchain()
        folder = self.root / "out"
        folder.mkdir()
        (folder / "pad.html.provenance.json").mkdir()
        self.assertIn("regular file", self.build("--target", "web", "--output", "out/pad.html", "--replace"))
        self.assertFalse((self.root / "tests").exists())
        self.assertFalse((folder / "pad.html").exists())

    def test_check_build_matches_local_source_artifact_and_compiler(self):
        self.cli("new", "pad")
        self.fake_toolchain()
        self.build("--target", "program", status=0)
        artifact = self.root / "pad/dist/pad.wasm"
        receipt = artifact.with_name(artifact.name + ".provenance.json")
        env = dict(os.environ, PATH=str(self.root), ROC="roc", ZIG="zig")
        command = [sys.executable, str(TOOL), "check-build", "pad", str(artifact)]
        def check(*flags, status=0):
            proc = subprocess.run([*command, *flags], cwd=self.root, env=env, capture_output=True, text=True)
            self.assertEqual(proc.returncode, status, proc.stderr)
            self.assertNotIn("Traceback", proc.stderr)
            return proc.stdout if not status else proc.stderr

        self.assertIn("Verified kit program provenance", check("--target", "program"))
        self.assertIn("target mismatch", check("--target", "web", status=1))
        original = artifact.read_bytes()
        artifact.write_bytes(original + b"changed")
        self.assertIn("artifact digest mismatch", check(status=1))
        artifact.write_bytes(original)
        source = self.root / "pad/program/main.roc"
        original_source = source.read_bytes()
        source.write_bytes(original_source + b"\n# edit")
        self.assertIn("source entry digest mismatch", check(status=1))
        source.write_bytes(original_source)
        previous_receipt = receipt.read_text()
        record = json.loads(previous_receipt)
        record["compiler"]["entrypoint_sha256"] = "0" * 64
        receipt.write_text(json.dumps(record))
        self.assertIn("compiler entrypoint digest mismatch", check(status=1))
        receipt.write_text('{"schema":1,"schema":1}')
        self.assertIn("duplicate field", check(status=1))
        receipt.write_text(previous_receipt)
        self.assertIn("Verified kit program provenance", check())
        receipt.unlink()
        self.assertIn("regular file", check(status=1))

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
        self.assertEqual(groups, {"roc-world", *("id-" + n for n in
                         ("app-kit", "foundation", "interaction", "runtime", "scene", "sync", "live"))})
        # The shared world modules every app imports as `lib` are listed too.
        lib = [r for r in rows if r["package"] == "roc-world"]
        exports = re.search(r"^package \[([^\]]+)\]", (ROOT / "examples/roc-world/package.roc").read_text(), re.M)
        self.assertCountEqual([r["module"] for r in lib], [m.strip() for m in exports[1].split(",")])
        self.assertTrue(all(r["alias"] == "lib" and r["signatures"] for r in lib))
        self.assertIn("import lib.Pointer", self.cli("list", "pointer"))
        self.assertIn("get_strings_or", self.cli("list", "get_strings"))
        for name in groups - {"roc-world"}:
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
            expected = (
                {"app.toml", "core", "web", "program", "stdio"} if target == "all"
                else {"app.toml", "core"} if target == "core"
                else {"app.toml", "core", target}
            )
            self.assertEqual({p.name for p in dest.iterdir()}, expected)
            for manifest in dest.glob("*/main.roc"):
                for dep in re.findall(r'"([^"]+\.roc)"', manifest.read_text()):
                    self.assertTrue((manifest.parent / dep).is_file(), dep)
            self.assertIn(f'app_id = "{name}"', (dest / "core/App.roc").read_text())
            if target == "all":
                self.roc(dest, "core/main.roc")

    def test_scaffold_app_toml_contracts_and_dry_run(self):
        # Oracle: scaffolded app.toml manifests match crates/id-cli/src/app_manifest.rs
        # across every target and template, and --dry-run writes nothing to disk.
        dry = self.cli("new", "dry-app", "--template", "live", "--dry-run")
        self.assertIn("[dry-run]", dry)
        self.assertIn("app.toml", dry)
        self.assertFalse((self.root / "dry-app").exists())

        self.cli("bundle", "dry-bundle", "--package", "live", "--dry-run")
        self.assertFalse((self.root / "dry-bundle").exists())

        self.cli("new", "pad-dry", "--target", "web")
        dry_build = self.cli("build", "pad-dry", "--target", "web", "--dry-run")
        self.assertIn("[dry-run] would build web at", dry_build)
        self.assertFalse((self.root / "pad-dry/dist").exists())

        for template in ("editor", "live"):
            for target in ("all", "web", "program", "stdio", "core"):
                slug = f"{template}-{target}"
                self.cli("new", slug, "--target", target, "--template", template)
                dest = self.root / slug
                manifest = tomllib.loads((dest / "app.toml").read_text(encoding="utf-8"))
                self.assertEqual(manifest["app"]["id"], slug)
                self.assertEqual(manifest["app"]["name"], slug.replace("-", " ").title())
                if target == "program":
                    self.assertEqual(manifest["platforms"]["supported"], ["roc-world"])
                    self.assertNotIn("wasm_bundle", manifest["platforms"])
                    self.assertNotIn("web", manifest.get("interfaces", {}))
                elif target in ("all", "web"):
                    self.assertEqual(manifest["interfaces"]["web"]["route"], f"/{slug}")
                    self.assertEqual(manifest["platforms"]["wasm_bundle"], f"web/{slug}-web.wasm")
                elif target == "stdio":
                    self.assertGreater(len(manifest["interfaces"]["cli"]["commands"]), 0)
                    self.assertNotIn("web", manifest.get("interfaces", {}))
                elif target == "core":
                    self.assertEqual(manifest["program"]["kind"], "roc-core")
                    self.assertEqual(manifest["platforms"]["supported"], [])
                    self.assertGreater(len(manifest["interfaces"]["cli"]["commands"]), 0)
                    self.assertNotIn("web", manifest.get("interfaces", {}))
                if template == "live":
                    self.assertEqual(manifest["platforms"]["permissions"], ["time.tick", "players"])
                    self.assertEqual(manifest["platforms"]["transport"]["latency_class"], "realtime")
                    self.assertEqual(manifest["platforms"]["transport"]["target_tick_hz"], 25)
                matrix = json.loads(self.cli("matrix", "--project", str(dest), "--verify", "--json"))
                self.assertEqual(matrix["errors"], [])
                self.assertEqual(matrix["app_count"], 1)
                hosts = matrix["apps"][0]["hosts"]
                if target == "core":
                    for h in ("web", "world", "stdio", "native", "android"):
                        self.assertEqual(hosts[h]["status"], "unsupported", f"{slug}.{h}")
                elif target == "stdio":
                    self.assertEqual(hosts["stdio"]["status"], "supported")
                    self.assertEqual(hosts["web"]["status"], "unsupported")
                elif target == "program":
                    self.assertTrue(matrix["apps"][0]["world_only"])
                    self.assertEqual(hosts["world"]["status"], "supported")
                    self.assertEqual(hosts["web"]["status"], "unsupported")
                elif target == "web":
                    self.assertEqual(hosts["web"]["status"], "supported")
                    self.assertEqual(hosts["world"]["status"], "unsupported")
                elif target == "all":
                    for h in ("web", "world", "stdio", "native", "android"):
                        self.assertEqual(hosts[h]["status"], "supported", f"{slug}.{h}")

    def test_live_web_offline_bindings_remain_intact(self):
        # Oracle: live_page() and room_archive() marker anchors survive UI upgrades,
        # and live.mjs / App.roc runtime invariants remain intact.
        from roc_kit_build import live_page
        self.cli("new", "river-test", "--template", "live", "--target", "all")
        dest = self.root / "river-test"
        fake_wasm = self.root / "fake.wasm"
        fake_wasm.write_bytes(b"\x00asm\x01\x00\x00\x00")
        html = live_page(ROOT, dest / "web", fake_wasm)
        self.assertIn("Content-Security-Policy", html)
        self.assertIn("<title>River Test</title>", html)
        self.assertIn('id="step"', html)
        self.assertIn('id="seed"', html)
        self.assertIn('id="variant"', html)
        raw_html = (dest / "web/index.html").read_text(encoding="utf-8")
        self.assertNotIn('href="./live.css"', html)
        self.assertEqual(html.count("Content-Security-Policy"), 1)
        original = '<link rel="stylesheet" href="./live.css">'
        formatted = '<link rel="stylesheet" href="./live.css" />'
        template = raw_html.replace(formatted, original)
        self.assertEqual(template.count(original), 1)
        for binding in (original, formatted, "", original + formatted):
            with self.subTest(binding=binding):
                (dest / "web/index.html").write_text(template.replace(original, binding), encoding="utf-8")
                if binding in (original, formatted):
                    self.assertEqual(live_page(ROOT, dest / "web", fake_wasm), html)
                else:
                    with self.assertRaisesRegex(ValueError, "required binding"):
                        live_page(ROOT, dest / "web", fake_wasm)
        self.assertEqual(raw_html.count("<body>"), 1)
        self.assertEqual(raw_html.count('href="/try/store/" id="home">Launchpad</a>'), 1)
        raw_js = (dest / "web/live.mjs").read_text(encoding="utf-8")
        self.assertEqual(raw_js.count('"./driftline.wasm"'), 1)
        self.assertIn("authority.elapsed += 1;", raw_js)
        self.assertNotIn("authority.elapsed += 40;", raw_js)
        self.assertIn("unrecordedPause", raw_js)
        self.assertIn("pauseBlocked", raw_js)
        self.assertIn("if (finished(frame.state))", raw_js)
        self.assertIn("const s = latest?.state || source?.state || initial;", raw_js)
        raw_roc = (dest / "core/App.roc").read_text(encoding="utf-8")
        self.assertIn("parse_u64 :", raw_roc)
        self.assertNotIn("seed_val == 999999", raw_roc)
        self.assertIn("if m.tick >= cur_limit", raw_roc)
        self.assertIn('\\"ranked\\":${eligible_s}', raw_roc)

    def test_cli_3352_and_python_minus_I_isolation(self):
        # Oracle: python3 -I works cleanly and #3352 rejects invalid flags/inputs with exit 2.
        proc = subprocess.run(
            [sys.executable, "-I", str(TOOL), "matrix", "--app", "eights", "--verify", "--json"],
            cwd=self.root, capture_output=True, text=True,
        )
        self.assertEqual(proc.returncode, 0, proc.stderr)
        data = json.loads(proc.stdout)
        self.assertEqual(data["apps"][0]["id"], "eights")
        for bad in (
            ("list", ""),
            ("list", "--all", ""),
            ("list", "--matched-signatures", "History"),
            ("new", ""),
            ("new", "   "),
            ("new", "a" * 56),
            ("new", "sneaky/."),
            ("new", "sub/sneaky/.."),
            ("new", "sneaky/./"),
            ("new", "sub\\my-app"),
            ("new", "foo\\..\\my-app"),
            ("bundle", "bdot/."),
            ("bundle", "bdot/.."),
            ("bundle", "bdot/./"),
            ("bundle", "."),
            ("bundle", ".."),
            ("build", ""),
            ("build", "pad", "--output", ""),
            ("matrix", "--app", ""),
            ("matrix", "--host", "bogus"),
            ("matrix", "--project", ""),
            ("matrix", "--app", "eights", "--ver"),
        ):
            with self.subTest(bad=bad):
                res = subprocess.run(
                    [sys.executable, "-I", str(TOOL), *bad],
                    cwd=self.root, capture_output=True, text=True,
                )
                self.assertEqual(res.returncode, 2, res.stderr)
        self.assertFalse((self.root / "sneaky").exists())
        self.assertFalse((self.root / "sub").exists())
        self.assertFalse((self.root / "sub\\my-app").exists())
        self.assertFalse((self.root / "bdot").exists())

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

    def test_game_starter(self):
        # Oracle: the seeded game template follows a fresh project's ID and
        # title, resolves the save, record and seed kits, and passes its own
        # round, refusal and replay expects.
        self.cli("new", "hunt", "--template", "game")
        dest = self.root / "hunt"
        self.assertEqual({p.name for p in dest.iterdir()}, {"app.toml", "core", "web", "program", "stdio"})
        app = (dest / "core/App.roc").read_text()
        self.assertIn('app_id = "hunt"', app)
        self.assertIn('title = "Hunt"', app)
        self.assertIn("Tape.replay", app)
        manifest = tomllib.loads((dest / "app.toml").read_text())
        self.assertIn("replayable saves", manifest["app"]["description"])
        for main in dest.glob("*/main.roc"):
            for dep in re.findall(r'"([^"]+\.roc)"', main.read_text()):
                self.assertTrue((main.parent / dep).is_file(), dep)
        self.roc(dest, "core/main.roc")

    def test_tool_starter(self):
        # Oracle: the calculator template renames every spelling of its app ID,
        # including inside graph keys, and passes the source app's own expects.
        self.cli("new", "tally", "--template", "tool")
        dest = self.root / "tally"
        app = (dest / "core/App.roc").read_text()
        self.assertIn('app_id = "tally"', app)
        self.assertNotIn("coffee-brew-ratio", app)
        self.assertIn("WorkspaceLine.apply", app)
        manifest = tomllib.loads((dest / "app.toml").read_text())
        self.assertIn("presets, history", manifest["app"]["description"])
        for main in dest.glob("*/main.roc"):
            for dep in re.findall(r'"([^"]+\.roc)"', main.read_text()):
                self.assertTrue((main.parent / dep).is_file(), dep)
        self.roc(dest, "core/main.roc")

    def test_board_starter(self):
        # Oracle: the board template is the packaged Lights Out game renamed
        # to core/App, reads clicks with Pointer.read, and passes its expects.
        self.cli("new", "glow-grid", "--template", "board")
        dest = self.root / "glow-grid"
        app = (dest / "core/App.roc").read_text()
        self.assertIn("App := {}.{", app)
        self.assertIn("Pointer.read", app)
        self.assertIn('RocJson.String("glow-grid")', app)
        self.assertNotIn("lights-out", app)
        self.assertNotIn("Lights Out", app)
        self.assertIn("package [App]", (dest / "core/main.roc").read_text())
        manifest = tomllib.loads((dest / "app.toml").read_text())
        self.assertIn("board puzzle", manifest["app"]["description"])
        for main in dest.glob("*/main.roc"):
            for dep in re.findall(r'"([^"]+\.roc)"', main.read_text()):
                self.assertTrue((main.parent / dep).is_file(), dep)
        self.roc(dest, "core/main.roc")

    def test_table_starter(self):
        # Oracle: the table template follows a fresh project's ID and title,
        # keeps hands private through the seated-table kit, and passes its own
        # deal, privacy, turn, commitment and replay expects.
        self.cli("new", "rook-night", "--template", "table")
        dest = self.root / "rook-night"
        app = (dest / "core/App.roc").read_text()
        self.assertIn('app_id = "rook-night"', app)
        self.assertIn('title = "Rook Night"', app)
        self.assertNotIn("High Trick", app)
        self.assertIn("Panel.seated_table", app)
        self.assertIn("Blake3.hash_bytes", app)
        manifest = tomllib.loads((dest / "app.toml").read_text())
        self.assertIn("hidden hands", manifest["app"]["description"])
        for main in dest.glob("*/main.roc"):
            for dep in re.findall(r'"([^"]+\.roc)"', main.read_text()):
                self.assertTrue((main.parent / dep).is_file(), dep)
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
        self.assertEqual(len(manifests), 7)
        for manifest in manifests:
            with self.subTest(package=manifest.parent.parent.name):
                self.roc(moved, str(manifest.relative_to(moved)))


if __name__ == "__main__":
    unittest.main()
