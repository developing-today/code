#!/usr/bin/env python3
"""Unit tests for check_declarations.py (stdlib unittest)."""

import copy
import importlib.util
import re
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


def valid_roc_platform_decl():
    decl = copy.deepcopy(MOD.load("wasm4.toml"))
    decl["kind"] = "roc-app-platform"
    decl["roc_app_platform"] = True
    decl["compatibility"] = {
        "upstream_name": "Example Roc Platform",
        "tier": "id-roc-catalog",
        "guest_format": "Plaza ABI v1 Wasm32 guest (.wasm)",
        "scope": "Runs measured majority of eligible catalog Roc apps.",
    }
    decl["conformance"] = {
        "gate": "id-platform-conformance",
        "issue": 21467,
        "catalog": "pkgs/id/apps",
        "eligible_count": 100,
        "runnable_count": 51,
        "exclusions": [
            {"reason": "requires unsupported host audio stream", "count": 30},
            {"reason": "requires interactive terminal tty", "count": 19},
        ],
        "evidence_ref": "issue #21467 platform_conformance_kit report digest sha256:test",
    }
    return decl


class CheckDeclarationsTests(unittest.TestCase):
    def test_repo_declarations_pass_cli(self):
        # Oracle: running check_declarations.py with no args against the repo
        # exits 0 and reports CHECK_OK covering all 23 cartridge machine declarations
        # with roc_app_platform = false.
        res = subprocess.run(
            [sys.executable, "-B", str(SCRIPT)],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(res.returncode, 0, msg=res.stdout + res.stderr)
        self.assertIn("CHECK_OK", res.stdout)
        self.assertIn("23 cartridge machine declarations", res.stdout)
        for name in ("chip8", "dos", "gb", "gba", "gbc", "genesis", "n64", "nes", "psx", "pyxel", "snes", "tic80", "wasm4"):
            self.assertIn(name, res.stdout)
        for path in MOD.discover_declaration_files(HERE):
            decl = MOD.load_path(path)
            self.assertEqual(decl["kind"], "cartridge-machine", msg=path.name)
            self.assertIs(decl["roc_app_platform"], False, msg=path.name)
            self.assertNotIn("conformance", decl, msg=path.name)

    def test_minimal_profile_preserves_legacy_identity(self):
        profile = MOD.load("minimal-profile.toml")
        self.assertEqual(profile["name"], "cartridge-machine-minimal")
        self.assertEqual(profile["aliases"], ["fantasy-console-minimal"])
        self.assertEqual(profile["version"], 2)
        self.assertEqual(profile["epoch"], 1)
        for field in ("name", "aliases"):
            bad = copy.deepcopy(profile)
            del bad[field]
            MOD.failures.clear()
            MOD.check_profile(bad)
            self.assertTrue(any("legacy alias required" in e for e in MOD.failures))
        MOD.failures.clear()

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

    def test_generic_discovery_validates_new_machine_and_rejects_forbidden_prefix(self):
        # Oracle: any *.toml file other than minimal-profile.toml is discovered
        # and validated; forbidden ambient prefixes and invalid TOML fail closed.
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            for name in ("wasm4.toml", "chip8.toml", "minimal-profile.toml"):
                shutil.copy2(HERE / name, tmp_path / name)

            # Adding a valid extra cartridge machine passes.
            shutil.copy2(HERE / "tic80.toml", tmp_path / "custom.toml")
            names, errs = MOD.run_checks(declarations_dir=tmp_path, id_root=MOD.ID_ROOT)
            self.assertEqual(errs, [])
            self.assertIn("custom", names)

            # Forbidden capability prefix fails.
            (tmp_path / "evil.toml").write_text(
                """
format_version = 1
kind = "cartridge-machine"
roc_app_platform = false
name = "evil"
display_name = "Evil"
version = 1
epoch = 1
provenance = "host-attested-catalogue"
companions = []

[compatibility]
upstream_name = "Evil"
tier = "clean-room-subset"
guest_format = "evil (.evl)"
scope = "Test fixture with forbidden fs.read capability."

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

    def test_non_fixed_bytecode_vm_honesty_flags_required(self):
        # Oracle: pyxel, liko12, and lowres-nx must each declare fixed_bytecode_vm = false;
        # flipping any of them to true triggers a check failure.
        for filename in ("pyxel.toml", "liko12.toml", "lowres-nx.toml"):
            with tempfile.TemporaryDirectory() as tmp:
                tmp_path = Path(tmp)
                for name in ("wasm4.toml", "chip8.toml", "minimal-profile.toml"):
                    shutil.copy2(HERE / name, tmp_path / name)
                text = (HERE / filename).read_text(encoding="utf-8")
                (tmp_path / filename).write_text(
                    text.replace("fixed_bytecode_vm = false", "fixed_bytecode_vm = true"),
                    encoding="utf-8",
                )
                _, errs = MOD.run_checks(declarations_dir=tmp_path, id_root=MOD.ID_ROOT)
                self.assertTrue(
                    any("fixed_bytecode_vm = false" in e and Path(filename).stem in e for e in errs),
                    msg=f"expected fixed_bytecode_vm failure for {filename}, got {errs}",
                )

    def test_legacy_kind_platform_rejected_fail_closed(self):
        # Oracle (#32083): legacy kind = "platform" is rejected fail-closed with a #32083 message.
        decl = copy.deepcopy(MOD.load("wasm4.toml"))
        decl["kind"] = "platform"
        MOD.failures.clear()
        MOD.check_format(decl, "legacy")
        self.assertTrue(
            any("legacy kind 'platform' is rejected (#32083)" in e for e in MOD.failures),
            msg=MOD.failures,
        )

    def test_missing_or_invalid_compatibility_table_rejected(self):
        # Oracle (#32083): [compatibility] with upstream_name, valid tier, guest_format,
        # and scope is mandatory on every declaration.
        decl = copy.deepcopy(MOD.load("wasm4.toml"))
        del decl["compatibility"]
        MOD.failures.clear()
        MOD.check_format(decl, "no-compat")
        self.assertTrue(any("[compatibility] table is required" in e for e in MOD.failures))

        bad_tier = copy.deepcopy(MOD.load("wasm4.toml"))
        bad_tier["compatibility"]["tier"] = "full-roc-platform"
        MOD.failures.clear()
        MOD.check_format(bad_tier, "bad-tier")
        self.assertTrue(any("compatibility.tier must be one of" in e for e in MOD.failures))

    def test_contradictory_kind_and_roc_app_platform_rejected(self):
        # Oracle (#32083): cartridge-machine with roc_app_platform=true or [conformance],
        # and roc-app-platform with roc_app_platform=false, must all fail closed.
        cm_true = copy.deepcopy(MOD.load("wasm4.toml"))
        cm_true["roc_app_platform"] = True
        MOD.failures.clear()
        MOD.check_format(cm_true, "cm-true")
        self.assertTrue(any("requires roc_app_platform = false" in e for e in MOD.failures))
        self.assertTrue(any("requires a [conformance] table" in e for e in MOD.failures))

        cm_conf = copy.deepcopy(MOD.load("wasm4.toml"))
        cm_conf["conformance"] = valid_roc_platform_decl()["conformance"]
        MOD.failures.clear()
        MOD.check_format(cm_conf, "cm-conf")
        self.assertTrue(
            any("must not carry a [conformance] promotion claim" in e for e in MOD.failures)
        )

        rp_false = valid_roc_platform_decl()
        rp_false["roc_app_platform"] = False
        MOD.failures.clear()
        MOD.check_format(rp_false, "rp-false")
        self.assertTrue(any("requires roc_app_platform = true" in e for e in MOD.failures))

    def test_promotion_gate_enforces_21467_majority_exclusions_and_evidence(self):
        # Oracle (#32083 + #21467): a roc-app-platform declaration passes ONLY with
        # gate="id-platform-conformance", issue=21467, strict majority
        # (runnable_count * 2 > eligible_count), exact exclusion sum, and #21467 evidence_ref.
        good = valid_roc_platform_decl()
        MOD.failures.clear()
        MOD.check_format(good, "good-roc")
        self.assertEqual(MOD.failures, [])

        # Missing [conformance] rejected.
        no_conf = valid_roc_platform_decl()
        del no_conf["conformance"]
        MOD.failures.clear()
        MOD.check_format(no_conf, "no-conf")
        self.assertTrue(any("requires a [conformance] table" in e for e in MOD.failures))

        # Exact 50% tie rejected (must be strict majority).
        tie = valid_roc_platform_decl()
        tie["conformance"]["eligible_count"] = 100
        tie["conformance"]["runnable_count"] = 50
        tie["conformance"]["exclusions"] = [{"reason": "unsupported", "count": 50}]
        MOD.failures.clear()
        MOD.check_format(tie, "tie")
        self.assertTrue(any("strict catalog majority" in e for e in MOD.failures))

        # Minority rejected.
        minority = valid_roc_platform_decl()
        minority["conformance"]["eligible_count"] = 10
        minority["conformance"]["runnable_count"] = 4
        minority["conformance"]["exclusions"] = [{"reason": "unsupported", "count": 6}]
        MOD.failures.clear()
        MOD.check_format(minority, "minority")
        self.assertTrue(any("strict catalog majority" in e for e in MOD.failures))

        # Mismatched exclusions count sum rejected.
        bad_sum = valid_roc_platform_decl()
        bad_sum["conformance"]["exclusions"] = [{"reason": "only partial", "count": 10}]
        MOD.failures.clear()
        MOD.check_format(bad_sum, "bad-sum")
        self.assertTrue(any("exclusions count sum" in e for e in MOD.failures))

        # Missing or non-#21467 evidence_ref rejected.
        bad_ref = valid_roc_platform_decl()
        bad_ref["conformance"]["evidence_ref"] = "anecdotal-demo-worked"
        MOD.failures.clear()
        MOD.check_format(bad_ref, "bad-ref")
        self.assertTrue(any("evidence_ref" in e for e in MOD.failures))

        # Bool masquerading as int for issue / counts rejected.
        bool_issue = valid_roc_platform_decl()
        bool_issue["conformance"]["issue"] = True
        MOD.failures.clear()
        MOD.check_format(bool_issue, "bool-issue")
        self.assertTrue(any("conformance.issue must be integer 21467" in e for e in MOD.failures))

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

    def test_bidirectional_compatibility_tier_id_roc_catalog_invariant(self):
        # Oracle (#32083 R2): compatibility.tier == 'id-roc-catalog' is forbidden on
        # cartridge-machine / fixture-subset, and required on roc-app-platform.
        cm_catalog = copy.deepcopy(MOD.load("wasm4.toml"))
        cm_catalog["compatibility"]["tier"] = "id-roc-catalog"
        MOD.failures.clear()
        MOD.check_format(cm_catalog, "cm-catalog")
        self.assertTrue(
            any("must not use compatibility.tier = 'id-roc-catalog'" in e for e in MOD.failures),
            msg=MOD.failures,
        )

        fs_catalog = copy.deepcopy(MOD.load("wasm4.toml"))
        fs_catalog["kind"] = "fixture-subset"
        fs_catalog["roc_app_platform"] = False
        fs_catalog["compatibility"]["tier"] = "id-roc-catalog"
        MOD.failures.clear()
        MOD.check_format(fs_catalog, "fs-catalog")
        self.assertTrue(
            any("must not use compatibility.tier = 'id-roc-catalog'" in e for e in MOD.failures),
            msg=MOD.failures,
        )

        for bad_tier in ("fixture-preview", "cartridge-runtime", "clean-room-subset"):
            rp_bad_tier = valid_roc_platform_decl()
            rp_bad_tier["compatibility"]["tier"] = bad_tier
            MOD.failures.clear()
            MOD.check_format(rp_bad_tier, f"rp-{bad_tier}")
            self.assertTrue(
                any("requires compatibility.tier = 'id-roc-catalog'" in e for e in MOD.failures),
                msg=f"expected tier failure for {bad_tier}, got {MOD.failures}",
            )

    def test_placeholder_evidence_ref_and_malformed_non_table_sections_fail_cleanly(self):
        # Oracle (#32083 R2/R3): standalone and composite placeholder evidence_ref tokens
        # fail closed while genuine #21467 refs pass; malformed non-table TOML sections
        # emit clean FAIL diagnostics without raising unhandled tracebacks.
        for bad_ref in (
            "none",
            "TODO",
            "TBD",
            "N/A",
            "pending",
            "unknown",
            "placeholder",
            "TODO #21467",
            "none #21467",
            "TBD #21467",
            "N/A #21467",
            "pending #21467",
            "unknown #21467",
            "placeholder #21467",
            "TODO: id-platform-conformance",
            "none (platform_conformance_kit.rs)",
            "#21467 TODO",
            "#21467 placeholder",
            "#21467 (pending)",
            "TBD - run #21467 later",
            "214670",
        ):
            decl = valid_roc_platform_decl()
            decl["conformance"]["evidence_ref"] = bad_ref
            MOD.failures.clear()
            MOD.check_format(decl, "bad-ref")
            self.assertTrue(
                any("evidence_ref" in e for e in MOD.failures),
                msg=f"expected reject for evidence_ref={bad_ref!r}",
            )

        for good_ref in (
            "#21467",
            "id-platform-conformance",
            "platform_conformance_kit.rs",
            "issue #21467 platform_conformance_kit report digest sha256:abc",
        ):
            decl = valid_roc_platform_decl()
            decl["conformance"]["evidence_ref"] = good_ref
            MOD.failures.clear()
            MOD.check_format(decl, "good-ref")
            self.assertEqual(
                MOD.failures,
                [],
                msg=f"expected pass for evidence_ref={good_ref!r}, got {MOD.failures}",
            )

        for field in ("capabilities", "performance", "specializations"):
            malformed = copy.deepcopy(MOD.load("wasm4.toml"))
            malformed[field] = "not-a-table"
            MOD.failures.clear()
            MOD.check_format(malformed, f"malformed-{field}")
            self.assertTrue(
                any(field in e for e in MOD.failures),
                msg=f"expected clean FAIL for {field}='not-a-table', got {MOD.failures}",
            )

        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            for name in ("chip8.toml", "minimal-profile.toml"):
                shutil.copy2(HERE / name, tmp_path / name)
            wasm4_text = (HERE / "wasm4.toml").read_text(encoding="utf-8")
            # Remove [components.display] section completely from wasm4.toml.
            broken_wasm4 = re.sub(
                r"\[components\.display\][\s\S]*?(?=\[components\.)",
                "",
                wasm4_text,
                count=1,
            )
            (tmp_path / "wasm4.toml").write_text(broken_wasm4, encoding="utf-8")
            _, errs = MOD.run_checks(declarations_dir=tmp_path, id_root=MOD.ID_ROOT)
            self.assertTrue(
                any("wasm4: display must be 160x160" in e for e in errs),
                msg=f"expected clean wasm4 display FAIL, got {errs}",
            )

        tic80 = MOD.load("tic80.toml")
        self.assertEqual(tic80["components"]["cartridge"]["supported_script_modes"], ["lua"])
        self.assertEqual(
            tic80["components"]["cartridge"]["unsupported_script_modes"],
            ["wasm", "js", "wren", "fennel", "janet", "python"],
        )

    def test_missing_and_malformed_minimal_profile_fail_cleanly_without_tracebacks(self):
        # Oracle (#32083 R3): missing minimal-profile.toml, invalid TOML syntax,
        # and non-table sections (e.g. capabilities = "bad") must record clean
        # FAIL diagnostics with zero uncaught exceptions.
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            for name in ("wasm4.toml", "chip8.toml"):
                shutil.copy2(HERE / name, tmp_path / name)

            # 1. Missing minimal-profile.toml
            _, errs = MOD.run_checks(declarations_dir=tmp_path, id_root=MOD.ID_ROOT)
            self.assertTrue(
                any("minimal-profile.toml" in e for e in errs),
                msg=f"expected clean FAIL for missing minimal-profile.toml, got {errs}",
            )

            # 2. Broken TOML syntax in minimal-profile.toml
            (tmp_path / "minimal-profile.toml").write_text("[[[broken profile\n", encoding="utf-8")
            _, errs = MOD.run_checks(declarations_dir=tmp_path, id_root=MOD.ID_ROOT)
            self.assertTrue(
                any("minimal-profile.toml" in e for e in errs),
                msg=f"expected clean FAIL for broken TOML syntax, got {errs}",
            )

            # 2b. Invalid UTF-8 bytes in minimal-profile.toml and a declaration *.toml file
            (tmp_path / "minimal-profile.toml").write_bytes(b"\xff\xfe\x00\x80")
            bad_utf8_decl = tmp_path / "bad-utf8.toml"
            bad_utf8_decl.write_bytes(b"\xff\xfe\x00\x80")
            try:
                _, errs = MOD.run_checks(declarations_dir=tmp_path, id_root=MOD.ID_ROOT)
                self.assertTrue(
                    any("minimal-profile.toml" in e for e in errs),
                    msg=f"expected clean FAIL for invalid UTF-8 minimal-profile.toml, got {errs}",
                )
                self.assertTrue(
                    any("bad-utf8: failed to parse TOML" in e for e in errs),
                    msg=f"expected clean FAIL for invalid UTF-8 declaration, got {errs}",
                )
            finally:
                bad_utf8_decl.unlink(missing_ok=True)

            # 3. Non-table sections in minimal-profile.toml (capabilities = "bad", etc.)
            for bad_body, expected_substr in (
                (
                    'format_version = 1\nkind = "profile"\nversion = 1\ncapabilities = "bad"\n',
                    "[capabilities] table is required",
                ),
                (
                    'format_version = 1\nkind = "profile"\nversion = 1\n'
                    'capabilities = "bad"\nbounds = "bad"\nstep = "bad"\nsnapshot = "bad"\nforbidden = "bad"\n',
                    "[bounds] table is required",
                ),
            ):
                (tmp_path / "minimal-profile.toml").write_text(bad_body, encoding="utf-8")
                _, errs = MOD.run_checks(declarations_dir=tmp_path, id_root=MOD.ID_ROOT)
                self.assertTrue(
                    any(expected_substr in e for e in errs),
                    msg=f"expected clean FAIL containing {expected_substr!r}, got {errs}",
                )

            # 4. Direct profile_gaps() call with malformed profile sections returns gap strings, never raises.
            wasm4 = MOD.load("wasm4.toml")
            gaps = MOD.profile_gaps(
                {
                    "capabilities": "bad",
                    "forbidden": "bad",
                    "bounds": "bad",
                    "step": "bad",
                    "snapshot": "bad",
                },
                wasm4,
            )
            self.assertTrue(any("capabilities.required is malformed" in g for g in gaps), msg=gaps)
            self.assertTrue(any("forbidden.capability_prefixes is malformed" in g for g in gaps), msg=gaps)
            self.assertTrue(any("bounds table is malformed" in g for g in gaps), msg=gaps)
            self.assertTrue(any("snapshot.max_bytes is malformed" in g for g in gaps), msg=gaps)

    def test_missing_or_corrupt_chip8_app_files_fail_cleanly_without_tracebacks(self):
        # Oracle (Q-1): missing apps/chip8, invalid UTF-8 Game.roc, malformed app.toml,
        # and non-table [platforms] in app.toml emit clean FAIL diagnostics with zero tracebacks.
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            decl_dir = tmp_path / "platforms" / "fantasy-console"
            decl_dir.mkdir(parents=True)
            for name in ("wasm4.toml", "chip8.toml", "minimal-profile.toml"):
                shutil.copy2(HERE / name, decl_dir / name)

            # 1. Missing apps/chip8 directory completely -> clean FAIL (no FileNotFoundError).
            _, errs = MOD.run_checks(declarations_dir=decl_dir, id_root=tmp_path)
            self.assertTrue(
                any("failed to read apps/chip8/game/Game.roc" in e for e in errs),
                msg=f"expected Game.roc FAIL, got {errs}",
            )
            self.assertTrue(
                any("failed to load apps/chip8/app.toml" in e for e in errs),
                msg=f"expected app.toml FAIL, got {errs}",
            )

            # 2. Invalid UTF-8 Game.roc and broken TOML app.toml -> clean FAIL.
            game_dir = tmp_path / "apps" / "chip8" / "game"
            game_dir.mkdir(parents=True)
            (game_dir / "Game.roc").write_bytes(b"\xff\xfe\x00\x80")
            (tmp_path / "apps" / "chip8" / "app.toml").write_text("[broken\n", encoding="utf-8")
            _, errs = MOD.run_checks(declarations_dir=decl_dir, id_root=tmp_path)
            self.assertTrue(
                any("failed to read apps/chip8/game/Game.roc" in e for e in errs),
                msg=f"expected invalid UTF-8 Game.roc FAIL, got {errs}",
            )
            self.assertTrue(
                any("failed to load apps/chip8/app.toml" in e for e in errs),
                msg=f"expected malformed app.toml FAIL, got {errs}",
            )

            # 3. Non-table platforms = "bad" in app.toml -> clean FAIL (no KeyError/TypeError).
            (tmp_path / "apps" / "chip8" / "app.toml").write_text(
                'platforms = "bad"\n', encoding="utf-8"
            )
            _, errs = MOD.run_checks(declarations_dir=decl_dir, id_root=tmp_path)
            self.assertTrue(
                any("app.toml must stay purity='pure'" in e for e in errs),
                msg=f"expected app.toml purity FAIL, got {errs}",
            )

            # 4. Q-1 bonus: passing id_root as str and >4300-digit Game.roc constant fail cleanly without tracebacks.
            (game_dir / "Game.roc").write_text(
                f"mem_size = {'9' * 5000}\nrom_base = 512\nfont_base = 80\nfb_w = 64\nfb_h = 32\nfb_len = 2048\n",
                encoding="utf-8",
            )
            _, errs = MOD.run_checks(declarations_dir=str(decl_dir), id_root=str(tmp_path))
            self.assertTrue(
                any("Game.roc mem_size (4096)" in e for e in errs),
                msg=f"expected clean mem_size FAIL for >4300-digit int, got {errs}",
            )

    def test_f3_digit_adjacent_placeholders_and_control_zero_width_chars_rejected(self):
        # Oracle (F3 / #21467): digit-adjacent placeholder concatenations, ASCII control chars,
        # and Unicode format/zero-width chars fail closed identically to JS system-registry.mjs,
        # without false positives on ordinary words containing substrings like 'stone'/'spending'.
        for bad_ref in (
            "#21467todo",
            "todo21467",
            "#21467pending",
            "none21467",
            "placeholder21467",
            "tbd21467",
            "unknown21467",
            "n/a21467",
            "#21467\x00",
            "#21467\nTODO",
            "#21467\r\nok",
            "#21467 pe\u200bnding",
            "#21467\u200b",
            "#21467\ufeff",
            "#21467 UN\u212aNOWN",
            "#21467 un\u212anown",
        ):
            decl = valid_roc_platform_decl()
            decl["conformance"]["evidence_ref"] = bad_ref
            MOD.failures.clear()
            MOD.check_format(decl, "f3-bad")
            self.assertTrue(
                any("evidence_ref" in e for e in MOD.failures),
                msg=f"expected F3 reject for evidence_ref={bad_ref!r}",
            )

        for good_ref in (
            "milestone #21467 report",
            "spending #21467 conformance",
            "conformance #21467 ok",
            "   #21467   ",
        ):
            decl = valid_roc_platform_decl()
            decl["conformance"]["evidence_ref"] = good_ref
            MOD.failures.clear()
            MOD.check_format(decl, "f3-good")
            self.assertEqual(
                MOD.failures,
                [],
                msg=f"expected F3 pass for evidence_ref={good_ref!r}, got {MOD.failures}",
            )

    def test_huge_toml_integer_literals_fail_cleanly_without_tracebacks(self):
        # Oracle (R3 Bonus #1): Python 3.12+ tomllib.load raises plain ValueError on
        # >4300-digit integer literals; declaration TOMLs, apps/chip8/app.toml, and
        # minimal-profile.toml must all emit clean FAIL diagnostics with zero tracebacks.
        huge_int = "9" * 5000
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            decl_dir = tmp_path / "platforms" / "fantasy-console"
            decl_dir.mkdir(parents=True)
            for name in ("wasm4.toml", "chip8.toml"):
                shutil.copy2(HERE / name, decl_dir / name)

            # 1. >4300-digit integer in a declaration *.toml file
            (decl_dir / "huge-int.toml").write_text(f"format_version = {huge_int}\n", encoding="utf-8")
            # 2. >4300-digit integer in minimal-profile.toml
            (decl_dir / "minimal-profile.toml").write_text(f"format_version = {huge_int}\n", encoding="utf-8")
            # 3. >4300-digit integer in apps/chip8/app.toml
            game_dir = tmp_path / "apps" / "chip8" / "game"
            game_dir.mkdir(parents=True)
            shutil.copy2(MOD.ID_ROOT / "apps" / "chip8" / "game" / "Game.roc", game_dir / "Game.roc")
            (tmp_path / "apps" / "chip8" / "app.toml").write_text(f"version = {huge_int}\n", encoding="utf-8")

            _, errs = MOD.run_checks(declarations_dir=decl_dir, id_root=tmp_path)
            self.assertTrue(
                any("huge-int: failed to parse TOML" in e for e in errs),
                msg=f"expected clean FAIL for huge-int.toml, got {errs}",
            )
            self.assertTrue(
                any("chip8 app: failed to load apps/chip8/app.toml" in e for e in errs),
                msg=f"expected clean FAIL for huge-int app.toml, got {errs}",
            )
            self.assertTrue(
                any("profile: failed to load minimal-profile.toml" in e for e in errs),
                msg=f"expected clean FAIL for huge-int minimal-profile.toml, got {errs}",
            )


if __name__ == "__main__":
    unittest.main()
