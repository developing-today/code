#!/usr/bin/env python3
"""Unit tests for check_declarations.py (stdlib unittest)."""

import importlib.util
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCRIPT = HERE / "check_declarations.py"

SPEC = importlib.util.spec_from_file_location("check_declarations", SCRIPT)
MOD = importlib.util.module_from_spec(SPEC)
assert SPEC and SPEC.loader
SPEC.loader.exec_module(MOD)


class CheckDeclarationsTests(unittest.TestCase):
    def test_repo_declarations_pass_cli(self):
        # Oracle: running check_declarations.py with no args against the repo
        # exits 0 and reports CHECK_OK including chip8, pyxel, tic80, wasm4.
        res = subprocess.run(
            [sys.executable, "-B", str(SCRIPT)],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(res.returncode, 0, msg=res.stdout + res.stderr)
        self.assertIn("CHECK_OK", res.stdout)
        for name in ("chip8", "pyxel", "tic80", "wasm4"):
            self.assertIn(name, res.stdout)

    def test_cli_rejects_stray_arguments_exit_2(self):
        # Oracle (#3352 strict CLI contract): any CLI argument exits 2 before
        # reading files and prints usage on stderr.
        for bad_args in (["--help"], ["wasm4.toml"], ["foo", "bar"]):
            res = subprocess.run(
                [sys.executable, "-B", str(SCRIPT), *bad_args],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(res.returncode, 2, msg=f"args={bad_args}")
            self.assertIn("usage:", res.stderr)

    def test_import_extractor_captures_non_lib_and_disallowed_imports(self):
        # Oracle: extract_roc_imports captures all top-level ^import modules
        # (including rng.Rng and non-lib prefixes), and check_chip8_imports
        # rejects both drift and ambient io/net/fs/time imports.
        sample = (
            "import lib.RocText\n"
            "import lib.RocJson\n"
            "import lib.Screen\n"
            "import rng.Rng\n"
            "import fs.File\n"
        )
        self.assertEqual(
            MOD.extract_roc_imports(sample),
            ["fs.File", "lib.RocJson", "lib.RocText", "lib.Screen", "rng.Rng"],
        )
        MOD.failures.clear()
        MOD.check_chip8_imports(sample)
        joined = "\n".join(MOD.failures)
        self.assertIn("disallowed ambient modules", joined)
        self.assertIn("fs.File", joined)
        self.assertIn("imports changed", joined)

    def test_generic_discovery_validates_new_platform_and_rejects_forbidden_prefix(self):
        # Oracle: any *.toml file other than minimal-profile.toml is discovered
        # and validated; forbidden ambient prefixes and invalid TOML fail closed.
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            for name in ("wasm4.toml", "chip8.toml", "minimal-profile.toml"):
                shutil.copy2(HERE / name, tmp_path / name)

            # Adding a valid extra platform passes.
            shutil.copy2(HERE / "tic80.toml", tmp_path / "custom.toml")
            names, errs = MOD.run_checks(declarations_dir=tmp_path, id_root=MOD.ID_ROOT)
            self.assertEqual(errs, [])
            self.assertIn("custom", names)

            # Forbidden capability prefix fails.
            (tmp_path / "evil.toml").write_text(
                """
format_version = 1
kind = "platform"
name = "evil"
display_name = "Evil"
version = 1
epoch = 1
provenance = "host-attested-catalogue"
companions = []

[components.display]
kind = "framebuffer"
[components.input]
kind = "gamepad"
[components.audio]
kind = "tone"

[capabilities]
required = ["display.framebuffer", "fs.read"]
optional = []

[performance]
class = "ecs-frame-locked"
""".strip()
                + "\n",
                encoding="utf-8",
            )
            _, errs = MOD.run_checks(declarations_dir=tmp_path, id_root=MOD.ID_ROOT)
            self.assertTrue(any("forbidden ambient prefix" in e and "evil" in e for e in errs))

            # Malformed TOML fails cleanly instead of crashing.
            (tmp_path / "broken.toml").write_text("[broken\n", encoding="utf-8")
            _, errs = MOD.run_checks(declarations_dir=tmp_path, id_root=MOD.ID_ROOT)
            self.assertTrue(any("broken: failed to parse TOML" in e for e in errs))

    def test_pyxel_honesty_flag_required(self):
        # Oracle: pyxel.toml must declare fixed_bytecode_vm = false; flipping it
        # to true triggers a check failure.
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            for name in ("wasm4.toml", "chip8.toml", "minimal-profile.toml"):
                shutil.copy2(HERE / name, tmp_path / name)
            pyxel_text = (HERE / "pyxel.toml").read_text(encoding="utf-8")
            (tmp_path / "pyxel.toml").write_text(
                pyxel_text.replace("fixed_bytecode_vm = false", "fixed_bytecode_vm = true"),
                encoding="utf-8",
            )
            _, errs = MOD.run_checks(declarations_dir=tmp_path, id_root=MOD.ID_ROOT)
            self.assertTrue(any("fixed_bytecode_vm = false" in e for e in errs))

    def test_import_extractor_handles_indented_and_skips_triple_quoted_strings(self):
        # Oracle: indented imports (including hyphenated module names) are
        # captured, while import-like text inside """ multiline strings is ignored.
        sample = (
            "  import foo.bar-baz\n"
            "doc = \"\"\"\n"
            "import fake.InsideString\n"
            "  import also.Fake\n"
            "\"\"\"\n"
            "import real.Mod\n"
        )
        self.assertEqual(
            MOD.extract_roc_imports(sample),
            ["foo.bar-baz", "real.Mod"],
        )

    def test_profile_gaps_rejects_bool_players_and_float_frame_rate(self):
        # Oracle: Python bool is a subclass of int and 60.0 == 60; profile_gaps
        # must reject non-integer players=True and frame_rate_hz=60.0.
        profile = MOD.load("minimal-profile.toml")
        wasm4 = MOD.load("wasm4.toml")
        self.assertEqual(MOD.profile_gaps(profile, wasm4), [])

        bool_players = MOD.load("wasm4.toml")
        bool_players["components"]["input"]["players"] = True
        self.assertIn("gamepads outside the bounds", MOD.profile_gaps(profile, bool_players))

        float_hz = MOD.load("wasm4.toml")
        float_hz["components"]["display"]["frame_rate_hz"] = 60.0
        self.assertIn(
            "display frame rate is not the profile step rate",
            MOD.profile_gaps(profile, float_hz),
        )

    def test_check_format_and_profile_gaps_reject_bool_float_and_string_values(self):
        # Oracle: strict is_int() checks reject format_version=True, audio.channels=4.0,
        # and storage.bytes="bad" without raising TypeError.
        profile = MOD.load("minimal-profile.toml")
        decl = MOD.load("wasm4.toml")
        decl["format_version"] = True
        MOD.failures.clear()
        MOD.check_format(decl, "bool-fmt")
        self.assertTrue(any("format_version must be 1" in e for e in MOD.failures))

        float_ch = MOD.load("wasm4.toml")
        float_ch["components"]["audio"]["channels"] = 4.0
        self.assertIn(
            "no tone synth with the profile's channel count",
            MOD.profile_gaps(profile, float_ch),
        )

        str_storage = MOD.load("wasm4.toml")
        str_storage["components"]["storage"]["bytes"] = "bad"
        gaps = MOD.profile_gaps(profile, str_storage)
        self.assertIn("save slot missing or larger than the bound", gaps)
        self.assertIn("memory or storage bytes invalid", gaps)

    def test_import_extractor_ignores_hash_inside_quotes_before_triple_quote(self):
        # Oracle: '#' inside a quoted string must not strip the opening '"""'
        # on the same line, so subsequent multiline string content is ignored.
        sample = (
            'x = "#" ++ """\n'
            "import io.Stdout\n"
            '"""\n'
            "import real.Mod\n"
        )
        self.assertEqual(MOD.extract_roc_imports(sample), ["real.Mod"])

    def test_check_profile_rejects_bool_and_float_format_version_and_step_hz(self):
        # Oracle: Python True == 1 and 60.0 == 60; check_profile must enforce
        # strict is_int() on format_version and step.hz.
        for bad_fmt in (True, 1.0):
            profile = MOD.load("minimal-profile.toml")
            profile["format_version"] = bad_fmt
            MOD.failures.clear()
            MOD.check_profile(profile)
            self.assertTrue(
                any("profile: format_version must be 1" in e for e in MOD.failures),
                msg=f"expected format_version failure for {bad_fmt!r}",
            )

        for bad_hz in (60.0, True):
            profile = MOD.load("minimal-profile.toml")
            profile["step"]["hz"] = bad_hz
            MOD.failures.clear()
            MOD.check_profile(profile)
            self.assertTrue(
                any("profile: the step clock must be 60 Hz" in e for e in MOD.failures),
                msg=f"expected step.hz failure for {bad_hz!r}",
            )


if __name__ == "__main__":
    unittest.main()
