"""Oracle for the Roc app packaging parity gate (#23089).

Builds small app folders in a temporary directory and checks that each kind
of drift between app.toml and the folder layout is reported, that a
consistent app passes, and that non-Roc apps are left alone. It also runs
the gate over the real catalog.
"""

from pathlib import Path
import subprocess
import tempfile
import unittest

from roc_app_packaging_parity import APPS_DIR, app_errors, check, main

FULL = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini",
        "roc-telnet", "roc-ssh"]


def manifest(app_id, supported, *, purity="pure", permissions=(), web=True, bundle=None):
    listed = ", ".join(f'"{item}"' for item in supported)
    perms = ", ".join(f'"{item}"' for item in permissions)
    text = f'[app]\nid = "{app_id}"\nname = "{app_id}"\n'
    if web:
        text += f'\n[interfaces.web]\nmode = "adapter"\nroute = "/{app_id}"\n'
    text += f'\n[platforms]\nsupported = [{listed}]\npurity = "{purity}"\npermissions = [{perms}]\n'
    text += f'wasm_bundle = "{bundle or f"web/{app_id}-web.wasm"}"\n'
    return text


class PackagingParity(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def app(self, app_id, text, folders=("web", "stdio", "program"), build=True):
        folder = self.root / app_id
        folder.mkdir()
        (folder / "app.toml").write_text(text, encoding="utf-8")
        for name in folders:
            (folder / name).mkdir()
            (folder / name / "main.roc").write_text("app [main] {}\n", encoding="utf-8")
        for name in folders if build else ():
            (folder / name / "build.sh").write_text("#!/bin/sh\n", encoding="utf-8")
        return folder

    def test_consistent_app_passes(self):
        self.assertEqual(app_errors(self.app("good", manifest("good", FULL))), [])

    def test_declared_platform_needs_its_entry_point(self):
        errors = app_errors(self.app("thin", manifest("thin", FULL), folders=("web", "program")))
        self.assertEqual(errors, ["thin: declares roc-stdio but has no stdio/main.roc"])

    def test_entry_point_needs_its_declaration(self):
        supported = [item for item in FULL if item != "roc-stdio"]
        errors = app_errors(self.app("quiet", manifest("quiet", supported)))
        self.assertEqual(errors, ["quiet: has stdio/main.roc but does not declare roc-stdio"])

    def test_web_needs_build_script_interface_and_bundle_path(self):
        text = manifest("webby", FULL, web=False, bundle="web/other.wasm")
        errors = app_errors(self.app("webby", text, build=False))
        self.assertIn("webby: declares roc-web-wasm but has no web/build.sh", errors)
        self.assertIn("webby: declares roc-web-wasm but has no [interfaces.web]", errors)
        self.assertTrue(any("wasm_bundle should be 'web/webby-web.wasm'" in e for e in errors))

    def test_stdio_and_world_need_build_scripts(self):
        folder = self.app("unbuilt", manifest("unbuilt", FULL))
        (folder / "stdio" / "build.sh").unlink()
        (folder / "program" / "build.sh").unlink()
        self.assertEqual(app_errors(folder), [
            "unbuilt: declares roc-stdio but has no stdio/build.sh",
            "unbuilt: declares roc-world but has no program/build.sh",
        ])

    def test_guildhall_world_has_no_exception(self):
        # Oracle: the previously excluded world follows every other app's rule.
        app_id = "guildhall-frontier"
        folder = self.app(app_id, manifest(app_id, FULL))
        (folder / "program" / "build.sh").unlink()
        self.assertEqual(app_errors(folder), [
            f"{app_id}: declares roc-world but has no program/build.sh",
        ])

    def test_world_shard_requires_fresh_output_for_each_entry(self):
        # Oracle: the selected app must produce its own nonempty module on
        # this invocation. Unselected and non-world apps need no build.
        host = self.root / "examples" / "roc-world"
        (host / "targets" / "wasm32").mkdir(parents=True)
        (host / "targets" / "wasm32" / "host.wasm").touch()
        script = host / "build-programs.sh"
        script.write_bytes((APPS_DIR.parent / "examples" / "roc-world" / script.name).read_bytes())
        (self.root / "apps" / "notes").mkdir(parents=True)
        for app in ("first", "second"):
            target = self.root / "apps" / app / "program"
            target.mkdir(parents=True)
            (target / "main.roc").touch()
        target = self.root / "apps" / "second" / "program"
        step = target / "build.sh"
        wasm = target / "second.wasm"
        for body, expected in (
            (None, 1),
            ("exit 1", 1),
            ("exit 0", 1),
            ('touch "$(dirname "$0")/second.wasm"', 1),
            ('echo built > "$(dirname "$0")/second.wasm"', 0),
        ):
            with self.subTest(body=body):
                wasm.write_text("stale", encoding="utf-8")
                if body is not None:
                    step.write_text(body, encoding="utf-8")
                result = subprocess.run(
                    ["bash", str(script), "--shard", "1/2"], capture_output=True, text=True, timeout=10,
                )
                self.assertEqual(result.returncode, expected, result.stderr)

    def test_line_surfaces_need_the_world_program(self):
        supported = [item for item in FULL if item != "roc-world"]
        errors = app_errors(self.app("lines", manifest("lines", supported, purity="impure"),
                                     folders=("web", "stdio")))
        self.assertEqual(len(errors), 1)
        self.assertIn("without roc-world", errors[0])

    def test_pure_world_app_declares_every_line_surface(self):
        errors = app_errors(self.app("plain", manifest("plain", FULL[:3])))
        self.assertEqual(len(errors), 1)
        self.assertIn("missing roc-html, roc-gopher, roc-gemini, roc-telnet, roc-ssh", errors[0])

    def test_live_apps_may_leave_line_surfaces_out(self):
        for perms in (["time.tick"], ["time.tick:5000"], ["players"]):
            with self.subTest(perms=perms):
                app_id = "live" + str(len(perms[0]))
                text = manifest(app_id, FULL[:3], purity="pure", permissions=perms)
                self.assertEqual(app_errors(self.app(app_id, text)), [])
        self.assertEqual(app_errors(self.app("ticker", manifest("ticker", FULL[:3], purity="impure"))), [])

    def test_non_roc_apps_are_skipped(self):
        folder = self.root / "notes"
        folder.mkdir()
        (folder / "app.toml").write_text('[app]\nid = "notes"\n[platforms]\nsupported = ["linux"]\n',
                                         encoding="utf-8")
        self.assertEqual(app_errors(folder), [])

    def test_broken_manifest_is_reported(self):
        folder = self.root / "broken"
        folder.mkdir()
        (folder / "app.toml").write_text("[app\n", encoding="utf-8")
        self.assertTrue(app_errors(folder)[0].startswith("broken: app.toml does not parse"))

    def test_main_exit_codes(self):
        self.app("good", manifest("good", FULL))
        self.assertEqual(main(["--apps-dir", str(self.root)]), 0)
        self.app("plain", manifest("plain", FULL[:3]))
        self.assertEqual(main(["--apps-dir", str(self.root)]), 1)
        self.assertEqual(main(["--apps-dir", str(self.root / "missing")]), 2)

    def test_real_catalog_is_consistent(self):
        count, errors = check(APPS_DIR)
        self.assertGreater(count, 300)
        self.assertEqual(errors, [])


if __name__ == "__main__":
    unittest.main()
