"""Focus checks for the opt-in Roc compiler and Wasm provenance receipt."""
import argparse
import json
import os
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

SCRIPT_DIR = str(Path(__file__).resolve().parent)
if SCRIPT_DIR not in sys.path:
    sys.path.insert(0, SCRIPT_DIR)

import roc_wasm_provenance as tool

PIN = "pinned"
WASM = b"\x00asm\x01\x00\x00\x00"


class Provenance(unittest.TestCase):
    def setUp(self):
        stage = TemporaryDirectory()
        self.addCleanup(stage.cleanup)
        self.root = Path(stage.name)
        self.compiler = self.root / "roc"
        self.compiler.write_bytes(b"compiler-one")
        self.source = self.root / "main.roc"
        self.source.write_text("# fixture")
        self.bundle = self.root / "bundle"

    def run_compiler(self, args, **kwargs):
        if args[1] == "version":
            return subprocess.CompletedProcess(args, 0, f"Roc compiler version {PIN}\n", "")
        self.assertEqual(args[1:4], ["build", "main.roc", "--target=wasm32"])
        self.assertEqual(kwargs["cwd"], self.root)
        output = Path(args[4].removeprefix("--output="))
        output.write_bytes(WASM)
        return subprocess.CompletedProcess(args, 0, "", "")

    def mock(self):
        return patch("roc_wasm_provenance.subprocess.run", side_effect=self.run_compiler)

    def test_build_and_check_require_matching_hashes(self):
        with self.mock():
            data = tool.build(self.compiler, PIN, self.source, self.bundle)
            self.assertEqual(data["compiler"], {"version": PIN, "entrypoint_sha256": tool.digest(self.compiler)})
            self.assertEqual(data["artifact"]["sha256"], tool.digest(self.bundle / tool.ARTIFACT))
            self.assertEqual(data["schema"], 2)
            self.assertEqual(data["source"],
                             {"name": "main.roc", "sha256": tool.digest(self.source)})
            tool.check(self.compiler, PIN, self.bundle)

    def test_normal_recipe_build_receipt_refuses_stale_output_and_drift(self):
        web = self.root / "sample-app/web"
        web.mkdir(parents=True)
        entry, recipe = web / "main.roc", web / "build.sh"
        entry.write_text("# entry")
        recipe.write_text("# reviewed recipe")
        output = web / "sample-app-web.wasm"
        def run(args, **kwargs):
            if args[1] == "version":
                return subprocess.CompletedProcess(args, 0, f"Roc compiler version {PIN}\n", "")
            self.assertEqual(args, ["bash", "./build.sh"])
            self.assertEqual(kwargs["cwd"], web)
            self.assertEqual(kwargs["env"]["ROC"], str(self.compiler))
            output.write_bytes(WASM + b"final")
            return subprocess.CompletedProcess(args, 0, "", "")
        with patch("roc_wasm_provenance.subprocess.run", side_effect=run):
            data = tool.build_app(self.compiler, PIN, web, self.bundle)
            self.assertEqual(data["artifact"]["sha256"], tool.digest(output))
            self.assertEqual(data["source"]["sha256"], tool.digest(entry))
            self.assertEqual(tool.check(self.compiler, PIN, self.bundle, source=entry), data)
            with self.assertRaisesRegex(ValueError, "existing app output"):
                tool.build_app(self.compiler, PIN, web, self.root / "another")
        output.unlink()
        def changed(args, **kwargs):
            result = run(args, **kwargs)
            if args[0] == "bash":
                entry.write_text("# changed")
            return result
        with patch("roc_wasm_provenance.subprocess.run", side_effect=changed):
            with self.assertRaisesRegex(ValueError, "entry or recipe changed"):
                tool.build_app(self.compiler, PIN, web, self.root / "changed")
        self.assertFalse((self.root / "changed").exists())

    def test_schema1_receipt_without_source_still_checks(self):
        with self.mock():
            tool.build(self.compiler, PIN, self.source, self.bundle)
            path = self.bundle / tool.RECEIPT
            data = json.loads(path.read_text())
            data["schema"] = 1
            del data["source"]
            path.write_text(json.dumps(data))
            self.assertEqual(tool.check(self.compiler, PIN, self.bundle), data)

    def test_malformed_source_receipt_is_rejected(self):
        with self.mock():
            tool.build(self.compiler, PIN, self.source, self.bundle)
            path = self.bundle / tool.RECEIPT
            raw = path.read_text()
            for mutate in (
                lambda d: d["source"].update(sha256="not-a-hash"),
                lambda d: d["source"].update(name="../main.roc"),
                lambda d: d["source"].update(name="main.txt"),
                lambda d: d.update(source=None),
            ):
                data = json.loads(raw)
                mutate(data)
                path.write_text(json.dumps(data))
                with self.assertRaisesRegex(ValueError, "invalid source"):
                    tool.check(self.compiler, PIN, self.bundle)

    def test_check_source_verifies_recorded_entry(self):
        with self.mock():
            tool.build(self.compiler, PIN, self.source, self.bundle)
            tool.check(self.compiler, PIN, self.bundle, source=self.source)
            self.source.write_text("# changed after build")
            with self.assertRaisesRegex(ValueError, "source entry name or SHA-256"):
                tool.check(self.compiler, PIN, self.bundle, source=self.source)

    def test_check_source_rejects_wrong_name_and_schema1(self):
        with self.mock():
            tool.build(self.compiler, PIN, self.source, self.bundle)
            twin = self.root / "other.roc"
            twin.write_text("# fixture")
            with self.assertRaisesRegex(ValueError, "source entry name or SHA-256"):
                tool.check(self.compiler, PIN, self.bundle, source=twin)
            path = self.bundle / tool.RECEIPT
            data = json.loads(path.read_text())
            data["schema"] = 1
            del data["source"]
            path.write_text(json.dumps(data))
            with self.assertRaisesRegex(ValueError, "does not record a source"):
                tool.check(self.compiler, PIN, self.bundle, source=self.source)

    def test_same_version_different_binary_is_rejected(self):
        with self.mock():
            tool.build(self.compiler, PIN, self.source, self.bundle)
            self.compiler.write_bytes(b"compiler-two")
            with self.assertRaisesRegex(ValueError, "compiler version or entrypoint SHA-256"):
                tool.check(self.compiler, PIN, self.bundle)

    def test_wasm_changed_does_not_pass_receipt(self):
        with self.mock():
            tool.build(self.compiler, PIN, self.source, self.bundle)
            (self.bundle / tool.ARTIFACT).write_bytes(WASM + b"\x00")
            with self.assertRaisesRegex(ValueError, "artifact SHA-256"):
                tool.check(self.compiler, PIN, self.bundle)

    def test_malformed_receipt_is_rejected_without_running_compiler(self):
        with self.mock() as run:
            tool.build(self.compiler, PIN, self.source, self.bundle)
            run.reset_mock()
            path = self.bundle / tool.RECEIPT
            data = json.loads(path.read_text())
            data["compiler"]["entrypoint_sha256"] = "not-a-hash"
            path.write_text(json.dumps(data))
            with self.assertRaisesRegex(ValueError, "invalid compiler"):
                tool.check(self.compiler, PIN, self.bundle)
            run.assert_not_called()

    def test_duplicate_top_level_or_nested_keys_are_rejected(self):
        with self.mock() as run:
            tool.build(self.compiler, PIN, self.source, self.bundle)
            path = self.bundle / tool.RECEIPT
            raw = path.read_text()
            for fragment in ('"schema": 2', '"version": "pinned"', '"name": "module.wasm"'):
                with self.subTest(fragment=fragment):
                    run.reset_mock()
                    self.assertIn(fragment, raw)
                    path.write_text(raw.replace(fragment, f"{fragment}, {fragment}"))
                    with self.assertRaisesRegex(ValueError, "duplicate field"):
                        tool.check(self.compiler, PIN, self.bundle)
                    run.assert_not_called()

    def test_unknown_fields_and_noncanonical_labels_are_rejected_early(self):
        with self.mock() as run:
            tool.build(self.compiler, PIN, self.source, self.bundle)
            path = self.bundle / tool.RECEIPT
            raw = path.read_text()
            cases = [
                (None, "timestamp", 1, "unexpected fields"),
                ("compiler", "version", ["pinned"], "invalid compiler version"),
                ("compiler", "version", " pinned ", "invalid compiler version"),
                ("compiler", "version", "different", "version in receipt differs from pin"),
                ("artifact", "name", "../module.wasm", "invalid Wasm artifact name"),
                ("artifact", "name", True, "invalid Wasm artifact name"),
            ]
            for section, field, value, message in cases:
                with self.subTest(section=section, field=field, value=value):
                    run.reset_mock()
                    data = json.loads(raw)
                    piece = data if section is None else data[section]
                    piece[field] = value
                    path.write_text(json.dumps(data))
                    with self.assertRaisesRegex(ValueError, message):
                        tool.check(self.compiler, PIN, self.bundle)
                    run.assert_not_called()

    def test_failed_build_cleans_output_and_cannot_reuse_existing_dir(self):
        with patch("roc_wasm_provenance.subprocess.run", side_effect=[
            subprocess.CompletedProcess([], 0, f"Roc compiler version {PIN}\n", ""),
            subprocess.CalledProcessError(1, "roc build"),
        ]):
            with self.assertRaises(subprocess.CalledProcessError):
                tool.build(self.compiler, PIN, self.source, self.bundle)
        self.assertFalse(self.bundle.exists())
        self.bundle.mkdir()
        preserve = self.bundle / "existing"
        preserve.write_text("keep")
        with self.mock(), self.assertRaises(FileExistsError):
            tool.build(self.compiler, PIN, self.source, self.bundle)
        self.assertEqual(preserve.read_text(), "keep")

    def test_memory_option_accepts_only_the_declared_bounds(self):
        self.assertEqual(tool.memory_value("1"), 1)
        self.assertEqual(tool.memory_value("4294967296"), 4294967296)
        for text in ("0", "-1", "4294967297", "1_000", "+100", " 100 ", "١٠٠", "01"):
            with self.subTest(text=text):
                with self.assertRaisesRegex(argparse.ArgumentTypeError, "Wasm memory must be in"):
                    tool.memory_value(text)

    def test_build_forwards_only_explicit_memory(self):
        with self.mock() as run:
            tool.build(self.compiler, PIN, self.source, self.bundle)
            baseline_args = run.call_args.args[0]
            self.assertEqual(baseline_args[5:], [])
            explicit = self.root / "explicit-bundle"
            tool.build(self.compiler, PIN, self.source, explicit, memory=65536)
            explicit_args = run.call_args.args[0]
            self.assertEqual(explicit_args[5:], ["--wasm-memory=65536"])
            self.assertTrue((explicit / tool.RECEIPT).is_file())

    def test_wrong_pin_never_builds(self):
        with self.mock() as run:
            with self.assertRaisesRegex(ValueError, "does not match pin"):
                tool.build(self.compiler, "different", self.source, self.bundle)
            self.assertEqual(run.call_count, 1)
        self.assertFalse(self.bundle.exists())

    def test_cli_selects_explicit_then_environment_then_path(self):
        path_roc = self.compiler
        env_roc = self.root / "env-roc"
        explicit_roc = self.root / "explicit-roc"
        explicit_link = self.root / "selected-roc"
        for candidate in (path_roc, env_roc, explicit_roc):
            candidate.write_text(candidate.name)
            candidate.chmod(0o700)
        explicit_link.symlink_to(explicit_roc.name)

        for env, arguments, chosen in (
            ({"ROC": env_roc.name}, ["--roc", str(explicit_link)], explicit_roc),
            ({"ROC": env_roc.name}, [], env_roc),
            ({}, [], path_roc),
        ):
            with self.subTest(chosen=chosen), \
                 patch.dict(os.environ, {"PATH": str(self.root), **env}, clear=True), \
                 patch.object(tool, "check") as check, redirect_stdout(StringIO()):
                result = tool.main([*arguments, "check", str(self.bundle)])
                self.assertEqual(result, 0)
                self.assertEqual(check.call_count, 1)
                compiler, pin, bundle = check.call_args.args
                self.assertEqual(compiler, chosen.resolve())
                self.assertTrue(pin)
                self.assertEqual(bundle, self.bundle)

    def test_cli_json_emits_only_a_successfully_verified_receipt(self):
        (self.root / "nix").mkdir()
        (self.root / "nix" / "roc-version").write_text(PIN + "\n")
        args = ["check", str(self.bundle), "--json"]
        with self.mock(), patch.object(tool, "ROOT", self.root), \
             patch.object(tool, "executable", return_value=self.compiler):
            receipt = tool.build(self.compiler, PIN, self.source, self.bundle)
            with redirect_stdout(StringIO()) as output, redirect_stderr(StringIO()) as errors:
                self.assertEqual(tool.main(args), 0)
            self.assertEqual(output.getvalue().count("\n"), 1)
            self.assertEqual(json.loads(output.getvalue()), receipt)
            self.assertEqual(errors.getvalue(), "")
            (self.bundle / tool.ARTIFACT).write_bytes(WASM + b"changed")
            with redirect_stdout(StringIO()) as output, redirect_stderr(StringIO()) as errors:
                self.assertEqual(tool.main(args), 1)
            self.assertEqual(output.getvalue(), "")
            self.assertIn("Wasm artifact SHA-256", errors.getvalue())

    def test_cli_does_not_fall_back_from_missing_explicit_compiler(self):
        self.compiler.chmod(0o700)
        errors = StringIO()
        with patch.dict(os.environ, {"PATH": str(self.root), "ROC": "roc"}, clear=True), \
             patch.object(tool, "check") as check, redirect_stderr(errors):
            result = tool.main(["--roc", "missing-roc", "check", str(self.bundle)])
            self.assertEqual(result, 1)
            self.assertIn("Roc compiler not found: missing-roc", errors.getvalue())
            check.assert_not_called()

    def test_cli_3352_rejects_empty_paths_before_tool_lookup(self):
        for bad in (
            ["check", ""],
            ["check", "  "],
            ["build", "", "bundle"],
            ["build", "main.roc", ""],
            ["build", "main.roc", "bundle", "--wasm-memory", "1_000"],
            ["build", "main.roc", "bundle", "--wasm-memory", "+100"],
            ["build", "main.roc", "bundle", "--wasm-memory", " 100 "],
            ["build", "main.roc", "bundle", "--wasm-memory", "١٠٠"],
        ):
            with self.subTest(bad=bad), patch("roc_wasm_provenance.executable") as exe, \
                 redirect_stderr(StringIO()), self.assertRaises(SystemExit) as raised:
                tool.main(bad)
            self.assertEqual(raised.exception.code, 2)
            exe.assert_not_called()

    def test_schema3_bind_post_process_preserves_raw_and_checks_shipped(self):
        # Oracle: upgrading a schema-2 bundle via bind_post_process records the
        # pre-opt raw_artifact digest alongside the post-opt shipped artifact
        # digest, and check() verifies compiler, source, and shipped Wasm.
        with self.mock():
            s2 = tool.build(self.compiler, PIN, self.source, self.bundle)
            shipped = self.root / "optimized.wasm"
            shipped.write_bytes(WASM + b"\x01\x02")
            s3 = tool.bind_post_process(
                self.bundle, shipped, "wasm-opt", "version 119", flags=["-Os", "--all-features"]
            )
            self.assertEqual(s3["schema"], 3)
            self.assertEqual(s3["raw_artifact"], s2["artifact"])
            self.assertEqual(s3["artifact"]["sha256"], tool.digest(shipped))
            self.assertEqual(s3["post_process"]["tool"], "wasm-opt")
            self.assertEqual(s3["post_process"]["flags"], ["-Os", "--all-features"])
            checked = tool.check(self.compiler, PIN, self.bundle, source=self.source)
            self.assertEqual(checked, s3)

    def test_schema3_rejects_malformed_raw_artifact_and_post_process(self):
        # Oracle: schema-3 receipts with invalid raw_artifact or post_process fail closed.
        with self.mock():
            tool.build(self.compiler, PIN, self.source, self.bundle)
            shipped = self.root / "optimized.wasm"
            shipped.write_bytes(WASM + b"\x03")
            tool.bind_post_process(self.bundle, shipped, "wasm-tools", "1.220.0", flags=["strip"])
            receipt_path = self.bundle / tool.RECEIPT
            raw = receipt_path.read_text(encoding="utf-8")
            for mutate, expected in (
                (lambda d: d["raw_artifact"].update(sha256="bad"), "invalid raw_artifact"),
                (lambda d: d["raw_artifact"].update(name="../x.wasm"), "invalid raw_artifact"),
                (lambda d: d["post_process"].update(tool=""), "invalid post_process"),
                (lambda d: d["post_process"].update(flags=[123]), "invalid post_process"),
            ):
                with self.subTest(expected=expected):
                    data = json.loads(raw)
                    mutate(data)
                    receipt_path.write_text(json.dumps(data), encoding="utf-8")
                    with self.assertRaisesRegex(ValueError, expected):
                        tool.check(self.compiler, PIN, self.bundle)

    def test_emit_sbom_outputs_valid_cyclonedx_15_with_raw_and_packages(self):
        # Oracle: emit_sbom generates pure-stdlib CycloneDX 1.5 JSON listing compiler,
        # shipped artifact, source entry, optional packages/*.roc, and schema-3 properties.
        with self.mock():
            tool.build(self.compiler, PIN, self.source, self.bundle)
            shipped = self.root / "optimized.wasm"
            shipped.write_bytes(WASM + b"\x04")
            s3 = tool.bind_post_process(self.bundle, shipped, "wasm-opt", "119", flags=["-Os"])
            pkg_dir = self.root / "packages"
            pkg_dir.mkdir()
            (pkg_dir / "helper.roc").write_text("module [x]\nx = 1\n", encoding="utf-8")
            out = self.root / "sboms" / "app.cdx.json"
            sbom = tool.emit_sbom(
                self.bundle, out, app_name="demo-app", app_version="1.2.3",
                platform="roc-web-wasm", packages_dir=pkg_dir,
            )
            disk = json.loads(out.read_text(encoding="utf-8"))
            self.assertEqual(sbom, disk)
            self.assertEqual(disk["bomFormat"], "CycloneDX")
            self.assertEqual(disk["specVersion"], "1.5")
            self.assertEqual(disk["metadata"]["component"]["name"], "demo-app")
            self.assertEqual(disk["metadata"]["component"]["version"], "1.2.3")
            props = {p["name"]: p["value"] for p in disk["metadata"]["component"]["properties"]}
            self.assertEqual(props["roc:raw_artifact:sha256"], s3["raw_artifact"]["sha256"])
            self.assertEqual(props["roc:post_process:tool"], "wasm-opt")
            self.assertEqual(props["roc:platform"], "roc-web-wasm")
            refs = {c["bom-ref"] for c in disk["components"]}
            self.assertIn(f"compiler:roc@{PIN}", refs)
            self.assertIn(f"artifact:{tool.ARTIFACT}", refs)
            self.assertIn("source:main.roc", refs)
            self.assertIn("roc-pkg:helper.roc", refs)


if __name__ == "__main__":
    unittest.main()
