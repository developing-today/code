#!/usr/bin/env python3
"""Tests for pkgs/id/scripts/check_platform_matrix.py (R4.01, T1.07).

Oracles:
  - Operator script argument contract (#3352): strict CLI parsing exits 2 on
    any unknown flag, stray positional, missing/empty option value, or invalid
    value before executing any subprocess or file write.
  - Real app.toml schema (`[platforms]` TOML table with `supported = [...]`).
  - Real runtime execution on `tic-tac-toe`, `vault`, and `pacifism` across all
    13 platforms with RFC 1436 Gopher, Gemtext, HTML, and escape-free stdio
    invariants.
"""

from __future__ import annotations

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SCRIPT_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPT_DIR.parents[2]
SCRIPT_PATH = SCRIPT_DIR / "check_platform_matrix.py"

if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

import check_platform_matrix as cpm  # noqa: E402


class TestCliContract3352(unittest.TestCase):
    """Oracle: AGENTS.md #3352 strict CLI argument contract (exit 2 on errors)."""

    def _run_cli(self, *args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [sys.executable, "-I", str(SCRIPT_PATH), *args],
            capture_output=True,
            text=True,
            cwd=str(REPO_ROOT),
            timeout=15,
        )

    def test_unknown_flag_exits_2(self) -> None:
        proc = self._run_cli("--bogus-flag")
        self.assertEqual(proc.returncode, 2)
        self.assertIn("--bogus-flag", proc.stderr)

    def test_stray_positional_exits_2(self) -> None:
        proc = self._run_cli("tic-tac-toe")
        self.assertEqual(proc.returncode, 2)
        self.assertIn("tic-tac-toe", proc.stderr)

    def test_missing_value_options_exit_2(self) -> None:
        for flag in ("--repo-root", "--mode", "--app", "--limit", "--timeout", "--out-json", "--out-md"):
            with self.subTest(flag=flag):
                proc = self._run_cli(flag)
                self.assertEqual(proc.returncode, 2)
                self.assertIn(flag, proc.stderr)

    def test_empty_equals_option_exits_2(self) -> None:
        for arg in ("--app=", "--mode=", "--limit=", "--timeout=", "--out-json=", "--out-md="):
            with self.subTest(arg=arg):
                proc = self._run_cli(arg)
                self.assertEqual(proc.returncode, 2)

    def test_whitespace_only_option_values_exit_2_before_io(self) -> None:
        for bad_args in (
            ("--app", "   "),
            ("--out-json", "   "),
            ("--out-json=   ",),
            ("--out-md", "   "),
            ("--out-md=   ",),
            ("--repo-root", "   "),
            ("--mode", "   "),
        ):
            with self.subTest(bad_args=bad_args):
                proc = self._run_cli(*bad_args)
                self.assertEqual(proc.returncode, 2)
                self.assertIn("usage error", proc.stderr)

    def test_invalid_mode_limit_timeout_exit_2(self) -> None:
        for bad_args in (
            ("--mode", "turbo"),
            ("--limit", "0"),
            ("--limit", "abc"),
            ("--timeout", "0"),
            ("--timeout", "-5"),
            ("--timeout", "nan"),
        ):
            with self.subTest(bad_args=bad_args):
                proc = self._run_cli(*bad_args)
                self.assertEqual(proc.returncode, 2)

    def test_help_exits_0(self) -> None:
        proc = self._run_cli("--help")
        self.assertEqual(proc.returncode, 0)
        self.assertIn("13", proc.stdout)
        self.assertIn("--mode", proc.stdout)


class TestTomlParsing(unittest.TestCase):
    """Oracle: real app.toml `[platforms].supported` dict + legacy list compat."""

    def test_tic_tac_toe_toml_dict_parsed(self) -> None:
        info = cpm.load_app_info(REPO_ROOT / "pkgs/id/apps/tic-tac-toe", repo_root=REPO_ROOT)
        self.assertTrue(info["has_app_toml"])
        self.assertEqual(info["id"], "tic-tac-toe")
        self.assertEqual(info["name"], "Tic Tac Toe")
        self.assertEqual(info["program_kind"], "roc-world")
        self.assertEqual(info["default_surface"], "text")
        self.assertTrue(info["line_mode"])
        self.assertEqual(info["purity"], "pure")
        self.assertIn("roc-web-wasm", info["platforms"])
        self.assertIn("roc-stdio", info["platforms"])
        self.assertIn("roc-gopher", info["platforms"])
        self.assertIn("roc-gemini", info["platforms"])
        self.assertIn("roc-ssh", info["platforms"])
        self.assertIn("roc-telnet", info["platforms"])
        self.assertGreaterEqual(len(info["platforms"]), 8)

    def test_legacy_list_platforms_handled(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            app_dir = Path(tmp) / "legacy-app"
            app_dir.mkdir()
            (app_dir / "app.toml").write_text(
                'platforms = ["roc-html", "roc-stdio"]\n',
                encoding="utf-8",
            )
            info = cpm.load_app_info(app_dir)
            self.assertEqual(info["platforms"], ["roc-html", "roc-stdio"])

    def test_broken_app_toml_reports_failed_status_and_exits_nonzero(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fake_repo = Path(tmp)
            app_dir = fake_repo / "pkgs/id/apps/broken-app"
            app_dir.mkdir(parents=True)
            (app_dir / "app.toml").write_text("[[[not valid toml\n", encoding="utf-8")
            proc = subprocess.run(
                [
                    sys.executable,
                    "-I",
                    str(SCRIPT_PATH),
                    "--repo-root",
                    str(fake_repo),
                    "--json",
                ],
                capture_output=True,
                text=True,
                cwd=str(REPO_ROOT),
                timeout=15,
            )
            self.assertEqual(proc.returncode, 1)
            report = json.loads(proc.stdout)
            self.assertEqual(report["app_count"], 1)
            entry = report["apps"][0]
            self.assertEqual(entry["id"], "broken-app")
            self.assertTrue(entry["toml_error"])
            for plat, cell in entry["platforms"].items():
                self.assertEqual(cell["status"], "failed", msg=f"expected failed for {plat}")
                self.assertTrue(
                    any("app.toml parse error" in msg for msg in cell["limitations"]),
                    msg=f"missing parse error limitation for {plat}: {cell}",
                )


class TestProtocolInvariants(unittest.TestCase):
    """Oracle: RFC 1436 Gopher, Gemtext, HTML, and plain-stdio escape invariants."""

    def test_gopher_rejects_ansi_and_unbounded_depth(self) -> None:
        bad_menu = [
            "i\x1b[31mRed\x1b[0m\tfake\t(NULL)\t0",
            "1Deep\t/apps/demo/a/b/c\tlocalhost\t70",
            ".",
        ]
        res = cpm.bounded_gopher_validate(bad_menu, "demo")
        self.assertFalse(res["ok"])
        joined = " | ".join(res["errors"])
        self.assertIn("ANSI/ESC", joined)
        self.assertIn("depth", joined)
        self.assertIn("type-7", joined)

    def test_gemini_rejects_raw_html_and_ansi(self) -> None:
        res = cpm.validate_gemini_output("# Title\n<div>leak</div>\n\x1b[1mbold\x1b[0m\n=> /x Go\n")
        self.assertFalse(res["ok"])
        joined = " | ".join(res["errors"])
        self.assertIn("ANSI", joined)
        self.assertIn("HTML", joined)

    def test_plain_stdio_rejects_ansi(self) -> None:
        res = cpm.validate_plain_stdio_output("hello \x1b[32mgreen\x1b[0m\n")
        self.assertFalse(res["ok"])
        self.assertIn("ANSI", " ".join(res["errors"]))


class TestRealAppExecutionAndMatrixSchema(unittest.TestCase):
    """Oracle: real execution on tic-tac-toe, vault, and pacifism across 13 platforms."""

    def test_three_real_apps_end_to_end_and_out_json(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            out_json = Path(tmp) / "matrix.json"
            out_md = Path(tmp) / "matrix.md"
            proc = subprocess.run(
                [
                    sys.executable,
                    "-I",
                    str(SCRIPT_PATH),
                    "--app",
                    "tic-tac-toe",
                    "--app",
                    "vault",
                    "--app",
                    "pacifism",
                    "--json",
                    "--out-json",
                    str(out_json),
                    "--out-md",
                    str(out_md),
                    "--timeout",
                    "20",
                ],
                capture_output=True,
                text=True,
                cwd=str(REPO_ROOT),
                timeout=90,
            )
            self.assertEqual(
                proc.returncode,
                0,
                msg=f"Expected exit 0, got {proc.returncode}\nSTDERR:\n{proc.stderr}\nSTDOUT:\n{proc.stdout[:1000]}",
            )
            self.assertTrue(out_json.is_file())
            self.assertTrue(out_md.is_file())

            report = json.loads(out_json.read_text(encoding="utf-8"))
            stdout_report = json.loads(proc.stdout)
            self.assertEqual(report, stdout_report)

            # Top-level schema
            self.assertEqual(report["schema_version"], "platform-matrix.v2")
            self.assertEqual(report["app_count"], 3)
            self.assertEqual(len(report["platforms"]), 13)
            self.assertEqual(tuple(report["platforms"]), cpm.PLATFORMS)
            self.assertEqual(tuple(report["statuses"]), cpm.STATUSES)
            self.assertEqual(set(report["totals"].keys()), set(cpm.PLATFORMS))

            by_id = {entry["id"]: entry for entry in report["apps"]}
            self.assertEqual(set(by_id.keys()), {"tic-tac-toe", "vault", "pacifism"})

            for app_id, expected_surface in (
                ("tic-tac-toe", "text"),
                ("vault", "semantic"),
                ("pacifism", "screen"),
            ):
                entry = by_id[app_id]
                self.assertEqual(entry["default_surface"], expected_surface)
                self.assertEqual(set(entry["platforms"].keys()), set(cpm.PLATFORMS))
                self.assertGreaterEqual(len(entry["declared_platforms"]), 8)

                # All statuses must be from the honest 5-state vocabulary.
                for plat, cell in entry["platforms"].items():
                    self.assertIn(cell["status"], cpm.STATUSES, msg=f"{app_id}:{plat}")
                    self.assertIsInstance(cell["limitations"], list)
                    self.assertNotEqual(cell["status"], "failed", msg=f"{app_id}:{plat}: {cell}")

                # Native/external platforms must never falsely claim verified_runtime.
                for host_plat in ("native-desktop", "bevy", "godot", "android", "hw-shell", "ssh", "telnet"):
                    self.assertNotEqual(
                        entry["platforms"][host_plat]["status"],
                        "verified_runtime",
                        msg=f"{app_id}:{host_plat} must not overclaim verified_runtime",
                    )
                    self.assertTrue(
                        len(entry["platforms"][host_plat]["limitations"]) > 0,
                        msg=f"{app_id}:{host_plat} must record honest limitations",
                    )

                # Real runtime verification occurred via staged WASM or roc-test.
                wasm_probe = entry["runtime_probes"]["web_wasm"]
                stdio_probe = entry["runtime_probes"]["stdio"]
                self.assertTrue(stdio_probe["executed"], msg=f"{app_id} stdio probe did not run")
                self.assertTrue(stdio_probe["ok"], msg=f"{app_id} stdio probe failed: {stdio_probe}")
                if wasm_probe["executed"]:
                    self.assertTrue(wasm_probe["ok"], msg=f"{app_id} wasm probe failed: {wasm_probe}")
                    self.assertGreater(wasm_probe["initial_view_len"], 0)
                    self.assertEqual(entry["platforms"]["web-wasm"]["status"], "verified_runtime")
                    self.assertTrue(entry["gopher_bounded"]["verified"])
                    self.assertTrue(entry["gopher_bounded"]["ok"])
                    self.assertGreater(entry["gopher_bounded"]["info_lines"], 0)
                    self.assertTrue(entry["gemini_validation"]["verified"])
                    self.assertTrue(entry["gemini_validation"]["ok"])
                    self.assertTrue(entry["web_html_validation"]["verified"])
                    self.assertTrue(entry["web_html_validation"]["ok"])

            # Honest capability-surface exclusions on hw-shell:
            # pacifism (screen, line_mode=false) & vault (notes/search.atlas) are unsupported;
            # tic-tac-toe (pure text line_mode=true) is degraded.
            self.assertEqual(by_id["pacifism"]["platforms"]["hw-shell"]["status"], "unsupported")
            self.assertEqual(by_id["vault"]["platforms"]["hw-shell"]["status"], "unsupported")
            self.assertEqual(by_id["tic-tac-toe"]["platforms"]["hw-shell"]["status"], "degraded")

            # Markdown output sanity
            md_text = out_md.read_text(encoding="utf-8")
            self.assertIn("13 platforms", md_text)
            for plat in cpm.PLATFORMS:
                self.assertIn(f"| {plat} |", md_text)


if __name__ == "__main__":
    unittest.main()
