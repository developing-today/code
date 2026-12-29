#!/usr/bin/env python3
"""Contract tests for check-provider-retirement-gate.sh (#5610).

Verifies that the retirement gate blocks retiring a provider while
configuration files still reference it, and passes once all
references are gone.
"""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts" / "check-provider-retirement-gate.sh"


def run_gate(args, env=None):
    return subprocess.run(
        ["bash", str(SCRIPT), *args],
        text=True,
        capture_output=True,
        check=False,
        env=env,
    )


class TestCheckProviderRetirementGate(unittest.TestCase):
    def test_no_references_passes(self):
        with tempfile.TemporaryDirectory(prefix="retirement-gate-") as tmp:
            cfg = Path(tmp) / "opencode.jsonc"
            cfg.write_text('{\n  "model": "native-provider/model"\n}\n')
            result = run_gate(["--config", str(cfg), "opencode-route"])
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("Retirement gate OK", result.stdout)

    def test_references_block_retirement(self):
        with tempfile.TemporaryDirectory(prefix="retirement-gate-") as tmp:
            cfg = Path(tmp) / "opencode.jsonc"
            cfg.write_text(
                "{\n"
                '  "model": "opencode-route/workhorse",\n'
                '  "small_model": "opencode-route/speed"\n'
                "}\n"
            )
            result = run_gate(["--config", str(cfg), "opencode-route"])
            self.assertEqual(result.returncode, 1)
            self.assertIn("Retirement BLOCKED", result.stderr)
            self.assertIn("opencode-route/workhorse", result.stderr)
            self.assertIn("opencode-route/speed", result.stderr)

    def test_multiple_files_checked(self):
        with tempfile.TemporaryDirectory(prefix="retirement-gate-") as tmp:
            clean = Path(tmp) / "clean.jsonc"
            clean.write_text('{\n  "model": "native/model"\n}\n')
            dirty = Path(tmp) / "dirty.jsonc"
            dirty.write_text(
                '{\n  "agents": {"a": {"model": "opencode-route/scout"}}\n}\n'
            )
            result = run_gate(
                ["--config", str(clean), "--config", str(dirty), "opencode-route"]
            )
            self.assertEqual(result.returncode, 1)
            self.assertIn("Retirement BLOCKED", result.stderr)
            self.assertIn(str(dirty), result.stderr)

    def test_multiple_providers(self):
        with tempfile.TemporaryDirectory(prefix="retirement-gate-") as tmp:
            cfg = Path(tmp) / "opencode.jsonc"
            cfg.write_text('{\n  "model": "old-provider/one"\n}\n')
            result = run_gate(["--config", str(cfg), "old-provider", "new-provider"])
            self.assertEqual(result.returncode, 1)
            self.assertIn("old-provider", result.stderr)
            self.assertIn(
                "Retirement gate OK: no references to provider 'new-provider'",
                result.stdout,
            )

    def test_missing_config_is_error(self):
        result = run_gate(["--config", "/nonexistent/opencode.jsonc", "opencode-route"])
        self.assertEqual(result.returncode, 2)
        self.assertIn("does not exist", result.stderr)

    def test_no_provider_is_usage_error(self):
        result = run_gate([])
        self.assertEqual(result.returncode, 2)
        self.assertIn("At least one provider ID", result.stderr)

    def test_allow_empty_with_no_default_configs(self):
        # Copy the script into an isolated tree whose repo root has no
        # .opencode config, and point HOME/XDG dirs at an empty temp dir,
        # so no default config resolves.
        with tempfile.TemporaryDirectory(prefix="retirement-gate-") as tmp:
            root = Path(tmp) / "repo"
            (root / "scripts").mkdir(parents=True)
            isolated = root / "scripts" / SCRIPT.name
            isolated.write_text(SCRIPT.read_text())
            home = Path(tmp) / "home"
            home.mkdir()
            env = os.environ.copy()
            env["HOME"] = str(home)
            env["XDG_CONFIG_HOME"] = str(home / "config")
            env["XDG_DATA_HOME"] = str(home / "data")
            env["XDG_STATE_HOME"] = str(home / "state")
            result = subprocess.run(
                ["bash", str(isolated), "--allow-empty", "opencode-route"],
                text=True,
                capture_output=True,
                check=False,
                env=env,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("--allow-empty", result.stdout)

    def test_provider_id_substring_of_others_passes(self):
        # Codex finding 4506371633 (PR #7679): matching is by provider
        # identity, not substring. Retiring "opencode" must not be
        # blocked by unrelated longer IDs or package names that merely
        # contain it.
        with tempfile.TemporaryDirectory(prefix="retirement-gate-") as tmp:
            cfg = Path(tmp) / "opencode.jsonc"
            cfg.write_text(
                "{\n"
                '  "model": "opencode-route/workhorse",\n'
                '  "provider": {"opencode-go.drewrypope": {}},\n'
                '  "plugin": ["@opencode/ai/providers/claude-code"]\n'
                "}\n"
            )
            result = run_gate(["--config", str(cfg), "opencode"])
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("Retirement gate OK", result.stdout)

    def test_provider_identity_key_and_model_block(self):
        # The identity forms that DO block: a provider key and a
        # "<id>/<model>" reference.
        with tempfile.TemporaryDirectory(prefix="retirement-gate-") as tmp:
            cfg = Path(tmp) / "opencode.jsonc"
            cfg.write_text(
                "{\n"
                '  "provider": {"opencode": {"options": {}}},\n'
                '  "model": "opencode/some-model"\n'
                "}\n"
            )
            result = run_gate(["--config", str(cfg), "opencode"])
            self.assertEqual(result.returncode, 1)
            self.assertIn("Retirement BLOCKED", result.stderr)

    def test_deployed_runtime_overlay_checked_despite_xdg_override(self):
        # Codex finding 4506371638 (PR #7679): the deployed runtime
        # overlay lives at the fixed $HOME/.local/state location
        # (home/common/default.nix OPENCODE_CONFIG) even when
        # XDG_STATE_HOME points elsewhere; the gate must check it.
        with tempfile.TemporaryDirectory(prefix="retirement-gate-") as tmp:
            root = Path(tmp) / "repo"
            (root / "scripts").mkdir(parents=True)
            isolated = root / "scripts" / SCRIPT.name
            isolated.write_text(SCRIPT.read_text())
            home = Path(tmp) / "home"
            overlay = home / ".local" / "state" / "opencode" / "opencode-runtime.jsonc"
            overlay.parent.mkdir(parents=True)
            overlay.write_text('{\n  "model": "opencode-route/workhorse"\n}\n')
            env = os.environ.copy()
            env["HOME"] = str(home)
            env["XDG_CONFIG_HOME"] = str(home / "config")
            env["XDG_DATA_HOME"] = str(home / "data")
            env["XDG_STATE_HOME"] = str(home / "other-state")
            result = subprocess.run(
                ["bash", str(isolated), "opencode-route"],
                text=True,
                capture_output=True,
                check=False,
                env=env,
            )
            self.assertEqual(result.returncode, 1, result.stderr)
            self.assertIn(str(overlay), result.stderr)

    def test_comment_only_references_pass(self):
        # Codex finding 4506184819 (PR #7679): a provider mentioned only
        # in JSONC comments (retirement history) is not an active
        # reference and must not block retirement.
        with tempfile.TemporaryDirectory(prefix="retirement-gate-") as tmp:
            cfg = Path(tmp) / "opencode.jsonc"
            cfg.write_text(
                "{\n"
                "  // openai-codex retired 2026-11-01; see history.\n"
                "  /* opencode-route was here,\n"
                "     multi-line note about opencode-route */\n"
                '  "model": "native-provider/model"\n'
                "}\n"
            )
            for provider in ("openai-codex", "opencode-route"):
                result = run_gate(["--config", str(cfg), provider])
                self.assertEqual(result.returncode, 0, (provider, result.stderr))
                self.assertIn("Retirement gate OK", result.stdout)

    def test_value_reference_still_blocks_when_comments_present(self):
        with tempfile.TemporaryDirectory(prefix="retirement-gate-") as tmp:
            cfg = Path(tmp) / "opencode.jsonc"
            cfg.write_text(
                "{\n"
                "  // opencode-route mentioned in a comment\n"
                '  "small_model": "opencode-route/speed"\n'
                "}\n"
            )
            result = run_gate(["--config", str(cfg), "opencode-route"])
            self.assertEqual(result.returncode, 1)
            self.assertIn("Retirement BLOCKED", result.stderr)
            self.assertIn("opencode-route/speed", result.stderr)

    def test_slashes_inside_strings_are_not_comments(self):
        with tempfile.TemporaryDirectory(prefix="retirement-gate-") as tmp:
            cfg = Path(tmp) / "opencode.jsonc"
            cfg.write_text(
                "{\n"
                '  "endpoint": "http://127.0.0.1:18750",\n'
                '  "model": "opencode-route/workhorse"\n'
                "}\n"
            )
            result = run_gate(["--config", str(cfg), "opencode-route"])
            self.assertEqual(result.returncode, 1)
            self.assertIn("opencode-route/workhorse", result.stderr)

    def test_disabled_providers_tombstone_passes(self):
        # Codex finding 4506484591 (PR #7679): an entry in
        # "disabled_providers" is a tombstone that SUPPRESSES a
        # retired provider (removing it would reactivate the provider
        # through the catalog); it is not an active reference and
        # must not block that provider's retirement.
        with tempfile.TemporaryDirectory(prefix="retirement-gate-") as tmp:
            cfg = Path(tmp) / "opencode.jsonc"
            cfg.write_text(
                "{\n"
                '  "disabled_providers": [\n'
                '    "google-vertex",\n'
                '    "openai-codex"\n'
                "  ],\n"
                '  "model": "native-provider/model"\n'
                "}\n"
            )
            for provider in ("google-vertex", "openai-codex"):
                result = run_gate(["--config", str(cfg), provider])
                self.assertEqual(result.returncode, 0, (provider, result.stderr))
                self.assertIn("Retirement gate OK", result.stdout)

    def test_disabled_tombstone_plus_active_reference_blocks(self):
        # The tombstone exclusion is scoped to the array: the same
        # provider referenced as a real key elsewhere still blocks.
        with tempfile.TemporaryDirectory(prefix="retirement-gate-") as tmp:
            cfg = Path(tmp) / "opencode.jsonc"
            cfg.write_text(
                "{\n"
                '  "disabled_providers": ["google-vertex"],\n'
                '  "provider": {"google-vertex": {"options": {}}}\n'
                "}\n"
            )
            result = run_gate(["--config", str(cfg), "google-vertex"])
            self.assertEqual(result.returncode, 1)
            self.assertIn("Retirement BLOCKED", result.stderr)

    def test_nested_disabled_providers_array_is_not_a_tombstone(self):
        # CodeRabbit finding 4506743525 (PR #7679): tombstone
        # filtering applies only to the TOP-LEVEL disabled_providers
        # list. A nested array with the same key inside provider or
        # plugin options is ordinary data; a provider/model reference
        # inside it must still block retirement.
        with tempfile.TemporaryDirectory(prefix="retirement-gate-") as tmp:
            cfg = Path(tmp) / "opencode.jsonc"
            cfg.write_text(
                "{\n"
                '  "provider": {"some-provider": {"options": {\n'
                '    "disabled_providers": ["opencode-route/workhorse"]\n'
                "  }}}\n"
                "}\n"
            )
            result = run_gate(["--config", str(cfg), "opencode-route"])
            self.assertEqual(result.returncode, 1, result.stderr)
            self.assertIn("Retirement BLOCKED", result.stderr)

    def test_unterminated_block_comment_fails_closed(self):
        # CodeRabbit finding 4506377624 (PR #7679): a block comment
        # that is never closed blanks the rest of the file; without a
        # fail-closed check, references after it would be hidden and
        # the gate would pass. The strip must error (exit 2 overall).
        with tempfile.TemporaryDirectory(prefix="retirement-gate-") as tmp:
            cfg = Path(tmp) / "opencode.jsonc"
            cfg.write_text(
                "{\n"
                "  /* retirement note that is never closed\n"
                '  "model": "opencode-route/workhorse"\n'
                "}\n"
            )
            result = run_gate(["--config", str(cfg), "opencode-route"])
            self.assertEqual(result.returncode, 2, result.stderr)
            self.assertIn("failing closed", result.stderr)

    def test_empty_provider_id_is_usage_error(self):
        # CodeRabbit finding 4506377635 (PR #7679), second half: an
        # empty provider ID would search for the patterns '""' and
        # '"/' and block on unrelated config; reject it up front.
        with tempfile.TemporaryDirectory(prefix="retirement-gate-") as tmp:
            cfg = Path(tmp) / "opencode.jsonc"
            cfg.write_text('{\n  "model": "native/model"\n}\n')
            result = run_gate(["--config", str(cfg), ""])
            self.assertEqual(result.returncode, 2)
            self.assertIn("must not be empty", result.stderr)

    @unittest.skipIf(
        hasattr(os, "geteuid") and os.geteuid() == 0,
        "root can read chmod-0 files; grep-error path not exercisable",
    )
    def test_unreadable_config_fails_closed(self):
        # Codex finding 4506184829 (PR #7679): a config that exists but
        # cannot be searched is a configuration error (exit 2), never
        # a silent "no references" pass.
        with tempfile.TemporaryDirectory(prefix="retirement-gate-") as tmp:
            cfg = Path(tmp) / "opencode.jsonc"
            cfg.write_text('{\n  "model": "native/model"\n}\n')
            cfg.chmod(0)
            try:
                result = run_gate(["--config", str(cfg), "opencode-route"])
            finally:
                cfg.chmod(0o644)
            self.assertEqual(result.returncode, 2, result.stderr)
            self.assertIn("failing closed", result.stderr)

    def test_help_with_junk_is_usage_error(self):
        # #23807: --help anywhere but alone swallows the malformed
        # command line and exits 0.
        for args in (
            ["--help", "--bogus"],
            ["--help", "extra"],
            ["provider", "--help"],
        ):
            result = run_gate(args)
            self.assertEqual(result.returncode, 2, (args, result.stdout, result.stderr))

    def _isolated_default_env(self, tmp):
        root = Path(tmp) / "repo"
        (root / "scripts").mkdir(parents=True)
        isolated = root / "scripts" / SCRIPT.name
        isolated.write_text(SCRIPT.read_text())
        home = Path(tmp) / "home"
        home.mkdir()
        env = os.environ.copy()
        env["HOME"] = str(home)
        env["XDG_CONFIG_HOME"] = str(home / "config")
        env["XDG_DATA_HOME"] = str(home / "data")
        env["XDG_STATE_HOME"] = str(home / "state")
        return isolated, home, env

    def test_empty_xdg_is_usage_error(self):
        # #23807: explicitly-empty XDG_CONFIG_HOME must not silently
        # default to $HOME/.config.
        with tempfile.TemporaryDirectory(prefix="retirement-gate-") as tmp:
            isolated, home, env = self._isolated_default_env(tmp)
            cfg_dir = home / ".config" / "opencode"
            cfg_dir.mkdir(parents=True)
            (cfg_dir / "opencode.jsonc").write_text("{}\n")
            env["XDG_CONFIG_HOME"] = ""
            result = subprocess.run(
                ["bash", str(isolated), "opencode-route"],
                text=True,
                capture_output=True,
                check=False,
                env=env,
            )
            self.assertEqual(result.returncode, 2, (result.stdout, result.stderr))
            self.assertIn("XDG_CONFIG_HOME is explicitly empty", result.stderr)

    def test_fifo_default_candidate_fails_closed(self):
        # #23807: a default candidate that exists as a FIFO is an
        # unchecked config, not a silent skip beside a clean one.
        with tempfile.TemporaryDirectory(prefix="retirement-gate-") as tmp:
            isolated, home, env = self._isolated_default_env(tmp)
            fifo_dir = home / "config" / "opencode"
            fifo_dir.mkdir(parents=True)
            os.mkfifo(fifo_dir / "opencode.jsonc")
            clean_dir = home / ".local" / "state" / "opencode"
            clean_dir.mkdir(parents=True)
            (clean_dir / "opencode-runtime.jsonc").write_text("{}\n")
            result = subprocess.run(
                ["bash", str(isolated), "opencode-route"],
                text=True,
                capture_output=True,
                check=False,
                env=env,
                timeout=30,
            )
            self.assertEqual(result.returncode, 2, (result.stdout, result.stderr))
            self.assertIn("not a regular file", result.stderr)


class TestCheckProviderConfigDrift(unittest.TestCase):
    def _write_fixture(self, tmp, *, cfg_text, gatherer_text, unit_text=None):
        cfg = Path(tmp) / "opencode.jsonc"
        cfg.write_text(cfg_text)
        gatherer = Path(tmp) / "gather-quota.ts"
        gatherer.write_text(gatherer_text)
        unit = None
        if unit_text is not None:
            unit = Path(tmp) / "quota-gatherer.service"
            unit.write_text(unit_text)
        return cfg, gatherer, unit

    def test_gated_disabled_provider_with_systemd_env_passes(self):
        # Oracle: meta is in disabled_providers and EXPLICIT_ASK_PROVIDERS,
        # mapped to META_RENEWAL_DISABLED in EXPLICIT_ASK_DISABLE_GATES, and
        # set to =1 in the systemd unit -> exit 0, 0 errors, 0 warnings.
        with tempfile.TemporaryDirectory(prefix="retirement-drift-") as tmp:
            cfg, gatherer, unit = self._write_fixture(
                tmp,
                cfg_text='{\n  "disabled_providers": ["meta"]\n}\n',
                gatherer_text=(
                    "const EXPLICIT_ASK_DISABLE_GATES: Readonly<Record<string, string>> = {\n"
                    '  meta: "META_RENEWAL_DISABLED",\n'
                    "};\n"
                    'const EXPLICIT_ASK_PROVIDERS = ["meta", "deepseek"];\n'
                ),
                unit_text="[Service]\nEnvironment=META_RENEWAL_DISABLED=1\n",
            )
            res = run_gate(
                [
                    "--check-config-drift",
                    "--config",
                    str(cfg),
                    "--gatherer",
                    str(gatherer),
                    "--systemd-unit",
                    str(unit),
                ]
            )
            self.assertEqual(res.returncode, 0, res.stderr)
            self.assertIn(
                "Config drift OK (gated): disabled provider 'meta'", res.stdout
            )
            self.assertIn("deepseek", res.stdout)
            self.assertEqual(res.stderr, "")

    def test_unconditional_disabled_provider_blocks(self):
        # Oracle: a disabled provider polled in EXPLICIT_ASK_PROVIDERS with no
        # gate or override annotation must fail with exit 1 naming the provider.
        with tempfile.TemporaryDirectory(prefix="retirement-drift-") as tmp:
            cfg, gatherer, unit = self._write_fixture(
                tmp,
                cfg_text='{\n  "disabled_providers": ["meta", "stale-one"]\n}\n',
                gatherer_text='const EXPLICIT_ASK_PROVIDERS = ["stale-one", "deepseek"];\n',
                unit_text="[Service]\n",
            )
            res = run_gate(
                [
                    "--check-config-drift",
                    "--config",
                    str(cfg),
                    "--gatherer",
                    str(gatherer),
                    "--systemd-unit",
                    str(unit),
                ]
            )
            self.assertEqual(res.returncode, 1, (res.stdout, res.stderr))
            self.assertIn("provider 'stale-one'", res.stderr)
            self.assertIn("unconditionally polled", res.stderr)

    def test_gated_provider_missing_systemd_env_blocks(self):
        # Oracle: having an EXPLICIT_ASK_DISABLE_GATES entry is insufficient if
        # the systemd unit omits Environment=<VAR>=1.
        with tempfile.TemporaryDirectory(prefix="retirement-drift-") as tmp:
            cfg, gatherer, unit = self._write_fixture(
                tmp,
                cfg_text='{\n  "disabled_providers": ["meta"]\n}\n',
                gatherer_text=(
                    'const EXPLICIT_ASK_DISABLE_GATES = { meta: "META_RENEWAL_DISABLED" };\n'
                    'const EXPLICIT_ASK_PROVIDERS = ["meta"];\n'
                ),
                unit_text="[Service]\n# Environment=META_RENEWAL_DISABLED=1\n",
            )
            res = run_gate(
                [
                    "--check-config-drift",
                    "--config",
                    str(cfg),
                    "--gatherer",
                    str(gatherer),
                    "--systemd-unit",
                    str(unit),
                ]
            )
            self.assertEqual(res.returncode, 1, (res.stdout, res.stderr))
            self.assertIn("Environment=META_RENEWAL_DISABLED=1", res.stderr)

    def test_explicit_override_annotation_passes(self):
        # Oracle: an explicit `// retirement-gate: override <id>` annotation
        # permits polling a disabled provider with exit 0.
        with tempfile.TemporaryDirectory(prefix="retirement-drift-") as tmp:
            cfg, gatherer, unit = self._write_fixture(
                tmp,
                cfg_text='{\n  "disabled_providers": ["legacy-pool"]\n}\n',
                gatherer_text=(
                    "// retirement-gate: override legacy-pool\n"
                    'const EXPLICIT_ASK_PROVIDERS = ["legacy-pool"];\n'
                ),
                unit_text="[Service]\n",
            )
            res = run_gate(
                [
                    "--check-config-drift",
                    "--config",
                    str(cfg),
                    "--gatherer",
                    str(gatherer),
                    "--systemd-unit",
                    str(unit),
                ]
            )
            self.assertEqual(res.returncode, 0, res.stderr)
            self.assertIn("Config drift OK (override)", res.stdout)

    def test_commented_out_explicit_ask_passes(self):
        with tempfile.TemporaryDirectory(prefix="retirement-drift-") as tmp:
            cfg, gatherer, _ = self._write_fixture(
                tmp,
                cfg_text='{\n  "disabled_providers": ["meta"]\n}\n',
                gatherer_text=(
                    "const EXPLICIT_ASK_PROVIDERS = [\n"
                    '  // "meta",\n'
                    '  "deepseek",\n'
                    "];\n"
                ),
            )
            res = run_gate(
                [
                    "--check-config-drift",
                    "--config",
                    str(cfg),
                    "--gatherer",
                    str(gatherer),
                ]
            )
            self.assertEqual(res.returncode, 0, res.stderr)

    def test_tos_warning_absent_from_disabled_warns_and_strict_fails(self):
        # Oracle: a ToS/Do-NOT-re-enable paragraph naming a provider absent
        # from disabled_providers warns (exit 0) by default and fails (exit 1)
        # under --strict-warnings; a LEAVES header in an unrelated paragraph
        # must not produce a false-positive warning for _commandcode.
        with tempfile.TemporaryDirectory(prefix="retirement-drift-") as tmp:
            cfg, gatherer, _ = self._write_fixture(
                tmp,
                cfg_text=(
                    "{\n"
                    '  // 2026-11-14 (code#9856): "_antigravity" joins the list below.\n'
                    "  // Google disabled this account for Terms of Service violation.\n"
                    "  // Do NOT re-enable this provider.\n"
                    '  // 2026-11-15: "_commandcode" LEAVES the list.\n'
                    "  // _antigravity stays: banned account, not a quota wall.\n"
                    '  "disabled_providers": ["meta"]\n'
                    "}\n"
                ),
                gatherer_text='const EXPLICIT_ASK_PROVIDERS = ["deepseek"];\n',
            )
            res_warn = run_gate(
                [
                    "--check-config-drift",
                    "--config",
                    str(cfg),
                    "--gatherer",
                    str(gatherer),
                ]
            )
            self.assertEqual(res_warn.returncode, 0, res_warn.stderr)
            self.assertIn("::warning::", res_warn.stderr)
            self.assertIn("_antigravity", res_warn.stderr)
            self.assertNotIn("_commandcode", res_warn.stderr)

            res_strict = run_gate(
                [
                    "--check-config-drift",
                    "--strict-warnings",
                    "--config",
                    str(cfg),
                    "--gatherer",
                    str(gatherer),
                ]
            )
            self.assertEqual(
                res_strict.returncode, 1, (res_strict.stdout, res_strict.stderr)
            )
            self.assertIn("--strict-warnings", res_strict.stderr)

    def test_tos_warning_clears_when_provider_is_disabled(self):
        with tempfile.TemporaryDirectory(prefix="retirement-drift-") as tmp:
            cfg, gatherer, _ = self._write_fixture(
                tmp,
                cfg_text=(
                    "{\n"
                    '  // 2026-11-14 (code#9856): "_antigravity" joins the list below.\n'
                    "  // Terms of Service violation. Do NOT re-enable.\n"
                    '  "disabled_providers": ["_antigravity"]\n'
                    "}\n"
                ),
                gatherer_text='const EXPLICIT_ASK_PROVIDERS = ["deepseek"];\n',
            )
            res = run_gate(
                [
                    "--check-config-drift",
                    "--strict-warnings",
                    "--config",
                    str(cfg),
                    "--gatherer",
                    str(gatherer),
                ]
            )
            self.assertEqual(res.returncode, 0, res.stderr)
            self.assertEqual(res.stderr, "")

    def test_drift_mode_strict_cli_contract(self):
        # Oracle (#3352): every invalid combination exits 2 before file IO.
        cases = [
            ["--check-config-drift", "extra-provider"],
            ["--gatherer", "/tmp/g.ts", "some-provider"],
            ["--systemd-unit", "/tmp/u.service", "some-provider"],
            ["--strict-warnings", "some-provider"],
            ["--check-config-drift", "--gatherer"],
            ["--check-config-drift", "--gatherer", ""],
            ["--check-config-drift", "--systemd-unit", ""],
            ["--check-config-drift", "--gatherer", "a", "--gatherer", "b"],
            ["--check-config-drift", "--help"],
            ["--check-config-drift", "--config=/tmp/a.jsonc"],
        ]
        for args in cases:
            res = run_gate(args)
            self.assertEqual(res.returncode, 2, (args, res.stdout, res.stderr))

    def test_drift_mode_missing_files_fail_closed(self):
        with tempfile.TemporaryDirectory(prefix="retirement-drift-") as tmp:
            cfg, gatherer, _ = self._write_fixture(
                tmp,
                cfg_text='{"disabled_providers": []}\n',
                gatherer_text="export const NOTHING = [];\n",
            )
            res_no_g = run_gate(
                [
                    "--check-config-drift",
                    "--config",
                    str(cfg),
                    "--gatherer",
                    f"{tmp}/missing.ts",
                ]
            )
            self.assertEqual(res_no_g.returncode, 2)
            res_no_u = run_gate(
                [
                    "--check-config-drift",
                    "--config",
                    str(cfg),
                    "--gatherer",
                    str(gatherer),
                    "--systemd-unit",
                    f"{tmp}/missing.service",
                ]
            )
            self.assertEqual(res_no_u.returncode, 2)
            res_bad_g = run_gate(
                [
                    "--check-config-drift",
                    "--config",
                    str(cfg),
                    "--gatherer",
                    str(gatherer),
                ]
            )
            self.assertEqual(res_bad_g.returncode, 2)
            self.assertIn("EXPLICIT_ASK_PROVIDERS", res_bad_g.stderr)

    def test_repo_live_config_drift_has_zero_errors(self):
        # Oracle: against this repo's tracked opencode.jsonc, gather-quota.ts,
        # and quota-gatherer.service, meta must be reported gated (0 errors)
        # and _antigravity's missing disabled_providers entry must be warned.
        res = run_gate(
            [
                "--check-config-drift",
                "--config",
                str(ROOT / ".opencode" / "opencode.jsonc"),
            ]
        )
        self.assertEqual(res.returncode, 0, res.stderr)
        self.assertIn("Config drift OK (gated): disabled provider 'meta'", res.stdout)
        self.assertIn("_antigravity", res.stderr)

    def test_override_ignored_in_strings_templates_and_block_comments(self):
        # Oracle: override annotations must only be honored in real `//` line
        # comments, never inside string/template literals or `/* ... */` blocks.
        bypass_fixtures = [
            'const doc = "// retirement-gate: override meta";\nconst EXPLICIT_ASK_PROVIDERS = ["meta"];\n',
            "const doc = '// retirement-gate: override meta';\nconst EXPLICIT_ASK_PROVIDERS = ['meta'];\n",
            'const doc = `// retirement-gate: override meta`;\nconst EXPLICIT_ASK_PROVIDERS = ["meta"];\n',
            '/*\n * Example: // retirement-gate: override meta\n */\nconst EXPLICIT_ASK_PROVIDERS = ["meta"];\n',
            '/* // retirement-gate: override meta */ const EXPLICIT_ASK_PROVIDERS = ["meta"];\n',
            '// See docs: // retirement-gate: override meta\nconst EXPLICIT_ASK_PROVIDERS = ["meta"];\n',
        ]
        for idx, gatherer_text in enumerate(bypass_fixtures):
            with tempfile.TemporaryDirectory(prefix="retirement-drift-ovr-") as tmp:
                cfg, gatherer, _ = self._write_fixture(
                    tmp,
                    cfg_text='{"disabled_providers": ["meta"]}\n',
                    gatherer_text=gatherer_text,
                )
                res = run_gate(
                    [
                        "--check-config-drift",
                        "--config",
                        str(cfg),
                        "--gatherer",
                        str(gatherer),
                    ]
                )
                self.assertEqual(
                    res.returncode,
                    1,
                    f"fixture {idx} bypassed gate: {res.stdout} {res.stderr}",
                )
                self.assertIn("unconditionally polled", res.stderr)

        # Real trailing line comment and real comment inside template ${...} must still work.
        for gatherer_text in (
            'const EXPLICIT_ASK_PROVIDERS = ["meta"]; // retirement-gate: override meta\n',
            'const s = `${\n  // retirement-gate: override meta\n  "x"}`;\nconst EXPLICIT_ASK_PROVIDERS = ["meta"];\n',
        ):
            with tempfile.TemporaryDirectory(prefix="retirement-drift-ovr-ok-") as tmp:
                cfg, gatherer, _ = self._write_fixture(
                    tmp,
                    cfg_text='{"disabled_providers": ["meta"]}\n',
                    gatherer_text=gatherer_text,
                )
                res = run_gate(
                    [
                        "--check-config-drift",
                        "--config",
                        str(cfg),
                        "--gatherer",
                        str(gatherer),
                    ]
                )
                self.assertEqual(res.returncode, 0, res.stderr)
                self.assertIn("Config drift OK (override)", res.stdout)

    def test_single_quoted_and_complex_ts_literals(self):
        # Oracle: single-quoted, double-quoted, static template literals,
        # escaped quotes, brackets inside strings, and regex literals must all
        # parse accurately without false negatives or false errors.
        with tempfile.TemporaryDirectory(prefix="retirement-drift-sq-") as tmp:
            cfg, gatherer, unit = self._write_fixture(
                tmp,
                cfg_text='{"disabled_providers": ["meta", "foo"]}\n',
                gatherer_text=(
                    "// const EXPLICIT_ASK_PROVIDERS = ['ignored'];\n"
                    "const url = 'foo/*';\n"
                    "const re = /\\/\\*/;\n"
                    "const EXPLICIT_ASK_PROVIDERS: readonly string[] = [\n"
                    "  'meta',\n"
                    "  'foo',\n"
                    "  'a\\]b',\n"
                    '  "it\'s",\n'
                    "  `static-tpl`,\n"
                    "];\n"
                ),
                unit_text="[Service]\n",
            )
            res = run_gate(
                [
                    "--check-config-drift",
                    "--config",
                    str(cfg),
                    "--gatherer",
                    str(gatherer),
                    "--systemd-unit",
                    str(unit),
                ]
            )
            self.assertEqual(res.returncode, 1, (res.stdout, res.stderr))
            self.assertIn("provider 'meta'", res.stderr)
            self.assertIn("provider 'foo'", res.stderr)

        with tempfile.TemporaryDirectory(prefix="retirement-drift-sq-gate-") as tmp:
            cfg, gatherer, unit = self._write_fixture(
                tmp,
                cfg_text='{"disabled_providers": ["meta", "foo"]}\n',
                gatherer_text=(
                    "const EXPLICIT_ASK_DISABLE_GATES = {\n"
                    "  'meta': 'META_RENEWAL_DISABLED',\n"
                    "  \"foo\": 'FOO_DISABLED',\n"
                    "};\n"
                    "const EXPLICIT_ASK_PROVIDERS = [\n"
                    "  'meta',\n"
                    "  'foo',\n"
                    "];\n"
                ),
                unit_text="[Service]\nEnvironment=META_RENEWAL_DISABLED=1 FOO_DISABLED=1\n",
            )
            res = run_gate(
                [
                    "--check-config-drift",
                    "--config",
                    str(cfg),
                    "--gatherer",
                    str(gatherer),
                    "--systemd-unit",
                    str(unit),
                ]
            )
            self.assertEqual(res.returncode, 0, res.stderr)
            self.assertIn(
                "Config drift OK (gated): disabled provider 'meta'", res.stdout
            )
            self.assertIn(
                "Config drift OK (gated): disabled provider 'foo'", res.stdout
            )

        # Unterminated block comment in TS must fail closed (exit 2).
        with tempfile.TemporaryDirectory(prefix="retirement-drift-unterm-") as tmp:
            cfg, gatherer, _ = self._write_fixture(
                tmp,
                cfg_text='{"disabled_providers": []}\n',
                gatherer_text='/* unterminated\nconst EXPLICIT_ASK_PROVIDERS = ["meta"];\n',
            )
            res = run_gate(
                [
                    "--check-config-drift",
                    "--config",
                    str(cfg),
                    "--gatherer",
                    str(gatherer),
                ]
            )
            self.assertEqual(res.returncode, 2, (res.stdout, res.stderr))

    def test_systemd_env_only_accepted_in_service_section(self):
        # Oracle: systemd.syntax(7) / systemd.exec(5) only honors Environment=
        # and UnsetEnvironment= directives under [Service], treats each quoted
        # word as a single assignment, resets on empty Environment=, applies
        # last-write-wins, and unsets matching keys via UnsetEnvironment=.
        bad_units = [
            "[Unit]\nEnvironment=META_RENEWAL_DISABLED=1\n[Service]\nExecStart=/bin/true\n",
            "[Install]\nEnvironment=META_RENEWAL_DISABLED=1\n[Service]\nExecStart=/bin/true\n",
            "Environment=META_RENEWAL_DISABLED=1\n[Service]\nExecStart=/bin/true\n",
            '[Service]\nEnvironment=FOO="META_RENEWAL_DISABLED=1"\n',
            # Per systemd.exec(5), double quotes wrap a single assignment whose
            # value may contain spaces (sets META_RENEWAL_DISABLED="1 OTHER=1").
            '[Service]\nEnvironment="META_RENEWAL_DISABLED=1 OTHER=1"\n',
            '[Service]\nEnvironment="FOO=bar META_RENEWAL_DISABLED=1"\n',
            "[Service]\nEnvironment='FOO=bar META_RENEWAL_DISABLED=1'\n",
            '[Service]\nEnvironment=FOO="bar META_RENEWAL_DISABLED=1"\n',
            "[Service]\nEnvironment=FOO='bar META_RENEWAL_DISABLED=1'\n",
            '[Service]\nEnvironment="FOO=bar\\" META_RENEWAL_DISABLED=1"\n',
            "[Service]\nEnvironment='FOO=bar\\' META_RENEWAL_DISABLED=1'\n",
            '[Service]\nEnvironment=META_RENEWAL_DISABLED="1 "\n',
            "[Service]\nEnvironment=FAKE_META_RENEWAL_DISABLED=1\n",
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=10\n",
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=1;comment\n",
            # Empty Environment= resets all prior Environment= entries.
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=1\nEnvironment=\n",
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=1\nEnvironment=   \n",
            # Last-write-wins overrides (later line and same line).
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=1\nEnvironment=META_RENEWAL_DISABLED=0\n",
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=1 META_RENEWAL_DISABLED=0\n",
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=1\nEnvironment=META_RENEWAL_DISABLED=\n",
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=1 META_RENEWAL_DISABLED=\n",
            '[Service]\nEnvironment=META_RENEWAL_DISABLED=1\nEnvironment="META_RENEWAL_DISABLED=0"\n',
            # UnsetEnvironment= removes named keys regardless of order relative
            # to Environment=, or removes matching KEY=VAL.
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=1\nUnsetEnvironment=META_RENEWAL_DISABLED\n",
            "[Service]\nUnsetEnvironment=META_RENEWAL_DISABLED\nEnvironment=META_RENEWAL_DISABLED=1\n",
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=1\nUnsetEnvironment=META_RENEWAL_DISABLED=1\n",
            # Even trailing backslash count (\\) does NOT continue the line.
            "[Service]\nEnvironment=A=\\\\\n  META_RENEWAL_DISABLED=1\n",
            # Reset in a second [Service] section clears earlier assignment.
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=1\n[Install]\nWantedBy=multi-user.target\n[Service]\nEnvironment=\n",
            # Commented-out directive ignored.
            "[Service]\n# Environment=META_RENEWAL_DISABLED=1\n",
            "[Service]\n; Environment=META_RENEWAL_DISABLED=1\n",
            # Unquoted invalid C-escapes must preserve the backslash (matching
            # quoted branch and systemd 255 rejecting invalid syntax).
            # Note: numeric/unicode C-escapes such as \1 fail closed (exit 2)
            # in test_systemd_unit_numeric_unicode_escapes_fail_closed.
            "[Service]\nEnvironment=\\META_RENEWAL_DISABLED=1\n",
            "[Service]\nEnvironment=META_RENEWAL_DISABLED\\=1\n",
            # KEY_RE must reject trailing \n (Python `$` matches before `\n`).
            "[Service]\nEnvironment=META_RENEWAL_DISABLED\\n=1\n",
            '[Service]\nEnvironment="META_RENEWAL_DISABLED\\n=1"\n',
            "[Service]\nEnvironment='META_RENEWAL_DISABLED\\n=1'\n",
            # Non-CRLF/LF/CR separators must not split directive lines.
            "[Service]\nEnvironment=FOO=a\u2028Environment=META_RENEWAL_DISABLED=1\n",
            "[Service]\nEnvironment=FOO=a\x0bEnvironment=META_RENEWAL_DISABLED=1\n",
            "[Service]\nEnvironment=FOO=a\x0cEnvironment=META_RENEWAL_DISABLED=1\n",
        ]
        good_units = [
            '[Service]\nEnvironment="META_RENEWAL_DISABLED=1" "OTHER=1"\n',
            '[Service]\nEnvironment="OTHER=val with spaces" "META_RENEWAL_DISABLED=1"\n',
            "[Service]\nEnvironment='META_RENEWAL_DISABLED=1'\n",
            '[Service]\nEnvironment=META_RENEWAL_DISABLED="1"\n',
            "[Service]\nEnvironment='FOO=\\\\' 'META_RENEWAL_DISABLED=1'\n",
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=1 # note\n",
            "[Service]\nEnvironment= \\\n  META_RENEWAL_DISABLED=1\n",
            # Comment lines (# and ;) inside a continuation are skipped.
            "[Service]\nEnvironment= \\\n# comment inside continuation\n; semicolon comment\n  META_RENEWAL_DISABLED=1\n",
            # Comment line ending in backslash does NOT swallow the next directive.
            "[Service]\n# comment \\\nEnvironment=META_RENEWAL_DISABLED=1\n",
            # Odd trailing backslash count (\\\) continues the line.
            "[Service]\nEnvironment=A=\\\\\\\n  META_RENEWAL_DISABLED=1\n",
            # Last-write-wins back to 1, and reset followed by re-assignment.
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=0 META_RENEWAL_DISABLED=1\n",
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=1\nEnvironment=\nEnvironment=META_RENEWAL_DISABLED=1\n",
            # Non-matching UnsetEnvironment= value leaves =1 active.
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=1\nUnsetEnvironment=META_RENEWAL_DISABLED=0\n",
            # Empty UnsetEnvironment= clears prior unset entries.
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=1\nUnsetEnvironment=META_RENEWAL_DISABLED\nUnsetEnvironment=\n",
            # UnsetEnvironment= outside [Service] is ignored.
            "[Unit]\nUnsetEnvironment=META_RENEWAL_DISABLED\n[Service]\nEnvironment=META_RENEWAL_DISABLED=1\n",
            # Multiple [Service] sections accumulate.
            "[Service]\nEnvironment=OTHER=1\n[Service]\nEnvironment=META_RENEWAL_DISABLED=1\n",
            # CRLF and bare CR line endings split lines per systemd.syntax(7).
            "[Service]\r\nEnvironment=META_RENEWAL_DISABLED=1\r\n",
            "[Service]\rEnvironment=META_RENEWAL_DISABLED=1\r",
        ]
        malformed_units = [
            '[Service]\nEnvironment="META_RENEWAL_DISABLED=1\n',
            "[Service]\nEnvironment='META_RENEWAL_DISABLED=1\n",
            '[Service]\nEnvironment=META_RENEWAL_DISABLED=1 FOO="unterminated\n',
            '[Service]\nEnvironment="FOO=bar\\"\n',
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=1\\\n",
        ]
        for idx, unit_text in enumerate(bad_units):
            with tempfile.TemporaryDirectory(
                prefix="retirement-drift-unit-bad-"
            ) as tmp:
                cfg, gatherer, unit = self._write_fixture(
                    tmp,
                    cfg_text='{"disabled_providers": ["meta"]}\n',
                    gatherer_text=(
                        'const EXPLICIT_ASK_DISABLE_GATES = { meta: "META_RENEWAL_DISABLED" };\n'
                        'const EXPLICIT_ASK_PROVIDERS = ["meta"];\n'
                    ),
                    unit_text=unit_text,
                )
                res = run_gate(
                    [
                        "--check-config-drift",
                        "--config",
                        str(cfg),
                        "--gatherer",
                        str(gatherer),
                        "--systemd-unit",
                        str(unit),
                    ]
                )
                self.assertEqual(
                    res.returncode,
                    1,
                    f"bad unit {idx} rc={res.returncode}: {unit_text!r} {res.stdout} {res.stderr}",
                )

        for idx, unit_text in enumerate(good_units):
            with tempfile.TemporaryDirectory(prefix="retirement-drift-unit-ok-") as tmp:
                cfg, gatherer, unit = self._write_fixture(
                    tmp,
                    cfg_text='{"disabled_providers": ["meta"]}\n',
                    gatherer_text=(
                        'const EXPLICIT_ASK_DISABLE_GATES = { meta: "META_RENEWAL_DISABLED" };\n'
                        'const EXPLICIT_ASK_PROVIDERS = ["meta"];\n'
                    ),
                    unit_text=unit_text,
                )
                res = run_gate(
                    [
                        "--check-config-drift",
                        "--config",
                        str(cfg),
                        "--gatherer",
                        str(gatherer),
                        "--systemd-unit",
                        str(unit),
                    ]
                )
                self.assertEqual(
                    res.returncode,
                    0,
                    f"good unit {idx} failed: {unit_text!r} {res.stderr}",
                )

        # Malformed/unterminated quotes or continuations must fail closed (exit 2).
        for idx, unit_text in enumerate(malformed_units):
            with tempfile.TemporaryDirectory(
                prefix="retirement-drift-unit-malformed-"
            ) as tmp:
                cfg, gatherer, unit = self._write_fixture(
                    tmp,
                    cfg_text='{"disabled_providers": ["meta"]}\n',
                    gatherer_text=(
                        'const EXPLICIT_ASK_DISABLE_GATES = { meta: "META_RENEWAL_DISABLED" };\n'
                        'const EXPLICIT_ASK_PROVIDERS = ["meta"];\n'
                    ),
                    unit_text=unit_text,
                )
                res = run_gate(
                    [
                        "--check-config-drift",
                        "--config",
                        str(cfg),
                        "--gatherer",
                        str(gatherer),
                        "--systemd-unit",
                        str(unit),
                    ]
                )
                self.assertEqual(
                    res.returncode,
                    2,
                    f"malformed unit {idx} rc={res.returncode}: {unit_text!r} {res.stdout} {res.stderr}",
                )

    def test_tos_warnings_backticks_multiline_body_and_block_comments(self):
        # Oracle: ToS/Do-NOT-re-enable warnings must detect backtick-quoted IDs,
        # IDs on line 2+ of a paragraph, and `/* ... */` block comments, while
        # ignoring fake comments inside JSON strings and LEAVES headers.
        warning_configs = [
            '{\n  // `badprov` (code#9999):\n  // Do NOT re-enable this provider.\n  "disabled_providers": []\n}\n',
            '{\n  // 2026-12-01 (code#9999):\n  // "badprov" was disabled for Terms of Service violation.\n  // Do NOT re-enable.\n  "disabled_providers": []\n}\n',
            '{\n  /* "badprov": Do NOT re-enable this provider. */\n  "disabled_providers": []\n}\n',
            '{\n  /*\n   * 2026-12-01 (code#9999):\n   * `badprov` permanently disabled.\n   */\n  "disabled_providers": []\n}\n',
        ]
        for idx, cfg_text in enumerate(warning_configs):
            with tempfile.TemporaryDirectory(prefix="retirement-drift-tos-") as tmp:
                cfg, gatherer, _ = self._write_fixture(
                    tmp,
                    cfg_text=cfg_text,
                    gatherer_text='const EXPLICIT_ASK_PROVIDERS = ["deepseek"];\n',
                )
                res_warn = run_gate(
                    [
                        "--check-config-drift",
                        "--config",
                        str(cfg),
                        "--gatherer",
                        str(gatherer),
                    ]
                )
                self.assertEqual(
                    res_warn.returncode, 0, f"cfg {idx}: {res_warn.stderr}"
                )
                self.assertIn(
                    "::warning::", res_warn.stderr, f"cfg {idx} missed warning"
                )
                self.assertIn("badprov", res_warn.stderr, f"cfg {idx} missed badprov")

                res_strict = run_gate(
                    [
                        "--check-config-drift",
                        "--strict-warnings",
                        "--config",
                        str(cfg),
                        "--gatherer",
                        str(gatherer),
                    ]
                )
                self.assertEqual(res_strict.returncode, 1, f"cfg {idx} strict passed")

        # JSON string containing comment-like warning text must NOT warn.
        with tempfile.TemporaryDirectory(prefix="retirement-drift-tos-str-") as tmp:
            cfg, gatherer, _ = self._write_fixture(
                tmp,
                cfg_text='{"note": "/* \\"notareal\\" Do NOT re-enable */", "disabled_providers": []}\n',
                gatherer_text='const EXPLICIT_ASK_PROVIDERS = ["deepseek"];\n',
            )
            res = run_gate(
                [
                    "--check-config-drift",
                    "--strict-warnings",
                    "--config",
                    str(cfg),
                    "--gatherer",
                    str(gatherer),
                ]
            )
            self.assertEqual(res.returncode, 0, res.stderr)
            self.assertEqual(res.stderr, "")

        # Backticked LEAVES header must not warn leaving provider; inline stays clause still warns.
        with tempfile.TemporaryDirectory(prefix="retirement-drift-tos-leaves-") as tmp:
            cfg, gatherer, _ = self._write_fixture(
                tmp,
                cfg_text=(
                    "{\n"
                    "  // 2026-12-01: `leaving` LEAVES the list.\n"
                    "  // `other` stays: banned account, not a quota wall.\n"
                    '  "disabled_providers": []\n'
                    "}\n"
                ),
                gatherer_text='const EXPLICIT_ASK_PROVIDERS = ["deepseek"];\n',
            )
            res = run_gate(
                [
                    "--check-config-drift",
                    "--config",
                    str(cfg),
                    "--gatherer",
                    str(gatherer),
                ]
            )
            self.assertEqual(res.returncode, 0, res.stderr)
            self.assertIn("other", res.stderr)
            self.assertNotIn("leaving", res.stderr)

    def test_systemd_unit_invalid_utf8_fails_cleanly(self):
        # Oracle: invalid UTF-8 bytes in a systemd unit fail closed (exit 2)
        # with a concise error message and no Python traceback.
        with tempfile.TemporaryDirectory(prefix="retirement-drift-utf8-") as tmp:
            cfg, gatherer, unit = self._write_fixture(
                tmp,
                cfg_text='{"disabled_providers": ["meta"]}\n',
                gatherer_text=(
                    'const EXPLICIT_ASK_DISABLE_GATES = { meta: "META_RENEWAL_DISABLED" };\n'
                    'const EXPLICIT_ASK_PROVIDERS = ["meta"];\n'
                ),
                unit_text="",
            )
            unit.write_bytes(
                b"[Service]\nEnvironment=META_RENEWAL_DISABLED=1\n# \xff\xfe\n"
            )
            res = run_gate(
                [
                    "--check-config-drift",
                    "--config",
                    str(cfg),
                    "--gatherer",
                    str(gatherer),
                    "--systemd-unit",
                    str(unit),
                ]
            )
            self.assertEqual(res.returncode, 2, (res.stdout, res.stderr))
            self.assertNotIn("Traceback", res.stdout)
            self.assertNotIn("Traceback", res.stderr)
            self.assertIn("error reading systemd unit", res.stderr)

    def test_systemd_unit_numeric_unicode_escapes_fail_closed(self):
        # Oracle: unsupported systemd numeric/unicode C-escapes (\x, \u, \U,
        # octal \[0-7]) in either Environment= or UnsetEnvironment= (unquoted
        # or quoted) must fail closed (exit 2) with a concise error message
        # and no Python traceback.
        escape_units = [
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=\\1\n",
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=1\nUnsetEnvironment=\\x4dETA_RENEWAL_DISABLED\n",
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=1\nUnsetEnvironment=\\115ETA_RENEWAL_DISABLED\n",
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=1\nUnsetEnvironment=\\u004dETA_RENEWAL_DISABLED\n",
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=1\nUnsetEnvironment=\\U0000004dETA_RENEWAL_DISABLED\n",
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=1\nUnsetEnvironment=META_RENEWAL_DISABLED=\\x31\n",
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=1\nUnsetEnvironment=META_RENEWAL_DISABLED=\\061\n",
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=1\nEnvironment=\\x4dETA_RENEWAL_DISABLED=0\n",
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=1\nEnvironment=\\115ETA_RENEWAL_DISABLED=0\n",
            '[Service]\nEnvironment=META_RENEWAL_DISABLED=1\nUnsetEnvironment="\\x4dETA_RENEWAL_DISABLED"\n',
            "[Service]\nEnvironment=META_RENEWAL_DISABLED=1\nUnsetEnvironment='\\x4dETA_RENEWAL_DISABLED'\n",
        ]
        for idx, unit_text in enumerate(escape_units):
            with tempfile.TemporaryDirectory(prefix="retirement-drift-cesc-") as tmp:
                cfg, gatherer, unit = self._write_fixture(
                    tmp,
                    cfg_text='{"disabled_providers": ["meta"]}\n',
                    gatherer_text=(
                        'const EXPLICIT_ASK_DISABLE_GATES = { meta: "META_RENEWAL_DISABLED" };\n'
                        'const EXPLICIT_ASK_PROVIDERS = ["meta"];\n'
                    ),
                    unit_text=unit_text,
                )
                res = run_gate(
                    [
                        "--check-config-drift",
                        "--config",
                        str(cfg),
                        "--gatherer",
                        str(gatherer),
                        "--systemd-unit",
                        str(unit),
                    ]
                )
                self.assertEqual(
                    res.returncode,
                    2,
                    f"escape unit {idx} rc={res.returncode}: {unit_text!r} {res.stdout} {res.stderr}",
                )
                self.assertNotIn("Traceback", res.stdout)
                self.assertNotIn("Traceback", res.stderr)
                self.assertIn("unsupported systemd C-escape", res.stderr)


if __name__ == "__main__":
    unittest.main()
