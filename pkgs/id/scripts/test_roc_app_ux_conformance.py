"""Unit tests for the baseline-ratcheted Roc app UX conformance gate.

Testing doctrine (doc/agents/testing-doctrine.md): every test names its
decidable oracle (explicit #3352 CLI contract, synthetic minimal app tree
model, or ratchet invariant).
"""

from __future__ import annotations

import io
import json
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import roc_app_ux_conformance as ux  # noqa: E402


def write_app(
    repo_root: Path,
    app_id: str,
    *,
    category: str,
    platforms: list[str] | None = None,
    permissions: list[str] | None = None,
    core_code: str | None = None,
    game_code: str | None = None,
    core_main: str | None = None,
    wrapper_code: str | None = None,
) -> Path:
    app_dir = repo_root / "pkgs" / "id" / "apps" / app_id
    app_dir.mkdir(parents=True, exist_ok=True)
    plats = platforms if platforms is not None else ["roc-world", "roc-stdio", "roc-web-wasm"]
    perms = permissions if permissions is not None else []
    plat_str = ", ".join(f'"{p}"' for p in plats)
    perm_str = ", ".join(f'"{p}"' for p in perms)
    (app_dir / "app.toml").write_text(
        f'[app]\nid = "{app_id}"\nname = "{app_id}"\n\n'
        f"[platforms]\nsupported = [{plat_str}]\npermissions = [{perm_str}]\n",
        encoding="utf-8",
    )
    if core_code is not None:
        (app_dir / "core").mkdir(exist_ok=True)
        (app_dir / "core" / "App.roc").write_text(core_code, encoding="utf-8")
    if core_main is not None:
        (app_dir / "core").mkdir(exist_ok=True)
        (app_dir / "core" / "main.roc").write_text(core_main, encoding="utf-8")
    if game_code is not None:
        (app_dir / "game").mkdir(exist_ok=True)
        (app_dir / "game" / "Game.roc").write_text(game_code, encoding="utf-8")
    if wrapper_code is not None:
        (app_dir / "stdio").mkdir(exist_ok=True)
        (app_dir / "stdio" / "main.roc").write_text(wrapper_code, encoding="utf-8")

    meta_path = repo_root / "pkgs" / "id-explorer" / "src" / "app-metadata.json"
    meta_path.parent.mkdir(parents=True, exist_ok=True)
    meta = json.loads(meta_path.read_text(encoding="utf-8")) if meta_path.is_file() else {}
    meta[app_id] = {"id": app_id, "category": category}
    meta_path.write_text(json.dumps(meta, indent=2), encoding="utf-8")
    return app_dir


class TestStripCommentsAndExpects(unittest.TestCase):
    def test_oracle_excludes_comments_and_single_and_multiline_expects(self) -> None:
        """Oracle: comments and expect lines/blocks are stripped; live code remains."""
        src = "\n".join([
            '# "time.tick" in comment',
            'real_line = "ok" # "pause" in trailing comment',
            'expect update(init(0), 0, "{\\"cap\\":\\"time.tick\\"}") == init(0)',
            "expect {",
            '    x = "time.tick"',
            '    y = "{"',
            "    x != y",
            "}",
            'live_sub = "time.tick:100"',
        ])
        out = ux.strip_comments_and_expects(src)
        self.assertIn("real_line", out)
        self.assertIn("live_sub", out)
        self.assertNotIn("pause", out)
        self.assertNotIn("cap", out)
        self.assertEqual(out.count("time.tick"), 1)


class TestArgContract3352(unittest.TestCase):
    def _expect_usage_error(self, argv: list[str], needle: str) -> None:
        err = io.StringIO()
        with redirect_stderr(err):
            with self.assertRaises(SystemExit) as ctx:
                ux.parse_args(argv)
        self.assertEqual(ctx.exception.code, 2)
        self.assertIn(needle, err.getvalue())

    def test_oracle_rejects_unknown_flag(self) -> None:
        """Oracle (#3352): unknown flag exits 2 naming the offending flag."""
        self._expect_usage_error(["--bogus"], "--bogus")

    def test_oracle_rejects_stray_positional(self) -> None:
        """Oracle (#3352): stray positional argument exits 2 naming it."""
        self._expect_usage_error(["extra-arg"], "extra-arg")

    def test_oracle_rejects_abbreviation(self) -> None:
        """Oracle (#3352): abbreviated option exits 2."""
        self._expect_usage_error(["--wr"], "--wr")

    def test_oracle_rejects_missing_and_empty_option_values(self) -> None:
        """Oracle (#3352): present-but-valueless or empty options exit 2."""
        self._expect_usage_error(["--repo-root"], "--repo-root")
        self._expect_usage_error(["--repo-root="], "--repo-root")
        self._expect_usage_error(["--baseline"], "--baseline")
        self._expect_usage_error(["--baseline="], "--baseline")

    def test_oracle_rejects_conflicting_modes(self) -> None:
        """Oracle (#3352): mutually exclusive --check and --write-baseline exit 2."""
        self._expect_usage_error(["--check", "--write-baseline"], "--write-baseline")

    def test_oracle_rejects_duplicate_flags(self) -> None:
        """Oracle (#3352): duplicate occurrences of any flag exit 2 before I/O."""
        self._expect_usage_error(["--check", "--check"], "--check")
        self._expect_usage_error(["--write-baseline", "--write-baseline"], "--write-baseline")
        self._expect_usage_error(["--json", "--json"], "--json")
        self._expect_usage_error(["--repo-root", "A", "--repo-root", "A"], "--repo-root")
        self._expect_usage_error(["--repo-root=A", "--repo-root", "B"], "--repo-root")
        self._expect_usage_error(["--baseline", "A", "--baseline", "A"], "--baseline")
        self._expect_usage_error(["--baseline=A", "--baseline=B"], "--baseline")

    def test_oracle_accepts_opt_equals_value(self) -> None:
        """Oracle (#3352): --opt=value parses identically to --opt value."""
        a = ux.parse_args(["--repo-root=/tmp/r", "--baseline=/tmp/b.json", "--json"])
        b = ux.parse_args(["--repo-root", "/tmp/r", "--baseline", "/tmp/b.json", "--json"])
        self.assertEqual(a.repo_root, b.repo_root)
        self.assertEqual(a.baseline, b.baseline)
        self.assertEqual(a.json, b.json)


class TestUxScanAndRatchet(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        (self.root / "pkgs" / "id" / "apps").mkdir(parents=True)
        (self.root / "pkgs" / "id" / "scripts").mkdir(parents=True)

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def test_oracle_dynamic_tick_detected_and_expect_only_excluded(self) -> None:
        """Oracle: time.tick in live .roc triggers real-time check; expect-only does not."""
        write_app(
            self.root,
            "dyn-game",
            category="game",
            permissions=[],
            game_code='wants = |_| "time.tick:100"\n',
        )
        write_app(
            self.root,
            "turn-game",
            category="game",
            permissions=[],
            game_code='expect update(init(0), 0, "{\\"cap\\":\\"time.tick\\"}") == init(0)\n',
        )
        write_app(
            self.root,
            "countdown-only",
            category="game",
            permissions=["time.tick"],
            game_code="Model : { pause : U64 }\n",
        )
        scan = ux.scan_repo(self.root)
        self.assertEqual(scan["summary"]["realtime_games"], 2)
        self.assertEqual(scan["gaps"]["realtime_missing_pause"], ["countdown-only", "dyn-game"])
        self.assertEqual(scan["gaps"]["realtime_missing_legend"], ["countdown-only", "dyn-game"])

    def test_oracle_kit_credit_and_wrapper_exclusion(self) -> None:
        """Oracle: id-app-kit grants help/reset credit; stdio wrapper does not leak."""
        write_app(
            self.root,
            "kit-util",
            category="utility",
            core_main='packages { kit: "../../../packages/id-app-kit/package.roc" }\n',
            core_code="update = |m, _, _| m\n",
        )
        write_app(
            self.root,
            "bare-util",
            category="utility",
            core_code="update = |m, _, _| m\n",
            wrapper_code='main = "help" => "reset" => "ok"\n',
        )
        write_app(
            self.root,
            "good-util",
            category="utility",
            core_code='update = |m, _, cmd| match cmd { "help" => m "reset" => m _ => m }\n',
        )
        write_app(
            self.root,
            "upper-util",
            category="utility",
            core_code='update = |m, _, cmd| match cmd { "HELP" => m "CLEAR" => m _ => m }\n',
        )
        write_app(
            self.root,
            "legend-game",
            category="game",
            permissions=["time.tick"],
            game_code='Model : { paused : Bool }\nview = |_| "[<][>] turn [FIRE] [P]"\n',
        )
        write_app(
            self.root,
            "js-service",
            category="utility",
            platforms=["linux"],
        )
        scan = ux.scan_repo(self.root)
        self.assertEqual(scan["summary"]["skipped_non_roc"], 1)
        self.assertEqual(scan["summary"]["kit_credited_apps"], 1)
        self.assertEqual(scan["gaps"]["non_game_missing_help"], ["bare-util"])
        self.assertEqual(scan["gaps"]["non_game_missing_reset"], ["bare-util"])
        self.assertEqual(scan["gaps"]["realtime_missing_pause"], [])
        self.assertEqual(scan["gaps"]["realtime_missing_legend"], [])

    def test_oracle_comment_only_kit_mention_does_not_grant_credit(self) -> None:
        """Oracle: comment-only id-app-kit / id-utility-kit mentions grant zero credit."""
        write_app(
            self.root,
            "comment-kit",
            category="utility",
            core_main="# TODO: adopt id-app-kit someday\n",
            core_code="# maybe id-utility-kit later\nupdate = |m, _, _| m\n",
        )
        scan = ux.scan_repo(self.root)
        self.assertEqual(scan["summary"]["kit_credited_apps"], 0)
        self.assertEqual(scan["summary"]["non_games_missing_help"], 1)
        self.assertEqual(scan["summary"]["non_games_missing_reset"], 1)
        self.assertEqual(scan["gaps"]["non_game_missing_help"], ["comment-kit"])
        self.assertEqual(scan["gaps"]["non_game_missing_reset"], ["comment-kit"])

    def test_oracle_real_utility_kit_import_still_credited(self) -> None:
        """Oracle: genuine id-utility-kit package import receives help/reset credit."""
        write_app(
            self.root,
            "real-util-kit",
            category="utility",
            core_main='packages { util: "../../../packages/id-utility-kit/package.roc" }\n',
            core_code="update = |m, _, _| m\n",
        )
        write_app(
            self.root,
            "real-app-kit",
            category="utility",
            core_main='packages { kit: "../../../packages/id-app-kit/package.roc" }\n',
            core_code="update = |m, _, _| m\n",
        )
        scan = ux.scan_repo(self.root)
        self.assertEqual(scan["summary"]["kit_credited_apps"], 2)
        self.assertEqual(scan["summary"]["non_games_missing_help"], 0)
        self.assertEqual(scan["summary"]["non_games_missing_reset"], 0)

    def test_oracle_string_literal_kit_mention_does_not_grant_credit(self) -> None:
        """Oracle: literal id-app-kit/id-utility-kit strings and body records grant zero credit."""
        write_app(
            self.root,
            "literal-kit-help",
            category="utility",
            core_code=(
                'about = "Powered by id-app-kit and id-utility-kit"\n'
                'update = |m, _, _| m\n'
            ),
        )
        write_app(
            self.root,
            "record-kit-fake",
            category="utility",
            core_code=(
                'meta = {\n'
                '    kit: "../../../packages/id-app-kit/package.roc",\n'
                '}\n'
                'update = |m, _, _| m\n'
            ),
        )
        write_app(
            self.root,
            "multiline-import-spoof",
            category="utility",
            core_code=(
                'doc = """\n'
                'import "../../../packages/id-app-kit/package.roc"\n'
                '"""\n'
                'update = |m, _, _| m\n'
            ),
        )
        write_app(
            self.root,
            "near-miss-pkg-path",
            category="utility",
            core_main=(
                'packages {\n'
                '    a: "../../../packages/id-app-kit-fork/package.roc",\n'
                '    b: "../../../packages/not-id-utility-kit/package.roc",\n'
                '    c: "see id-app-kit docs",\n'
                '}\n'
            ),
            core_code="update = |m, _, _| m\n",
        )
        scan = ux.scan_repo(self.root)
        self.assertEqual(scan["summary"]["kit_credited_apps"], 0)
        expected_missing = [
            "literal-kit-help",
            "multiline-import-spoof",
            "near-miss-pkg-path",
            "record-kit-fake",
        ]
        self.assertEqual(scan["gaps"]["non_game_missing_help"], expected_missing)
        self.assertEqual(scan["gaps"]["non_game_missing_reset"], expected_missing)

    def test_oracle_genuine_roc_kit_declarations_are_credited(self) -> None:
        """Oracle: app/package/packages headers and leading import statements grant kit credit."""
        write_app(
            self.root,
            "pkg-header-kit",
            category="utility",
            core_main=(
                "## Doc comment before header\n"
                "package [App] {\n"
                '    lib: "../../../examples/roc-world/package.roc",\n'
                '    kit: "../../../packages/id-app-kit/package.roc",\n'
                "}\n"
            ),
            core_code="update = |m, _, _| m\n",
        )
        write_app(
            self.root,
            "app-header-kit",
            category="utility",
            core_main=(
                "app [main!] {\n"
                '    pf: platform "../pf/main.roc",\n'
                '    kit: "../../../packages/id-app-kit/package.roc",\n'
                "}\n"
            ),
            core_code="update = |m, _, _| m\n",
        )
        write_app(
            self.root,
            "pkgs-alias-util-kit",
            category="utility",
            core_main='packages { pkgs: "../../../packages/id-utility-kit/package.roc" }\n',
            core_code="update = |m, _, _| m\n",
        )
        write_app(
            self.root,
            "quoted-import-kit",
            category="utility",
            core_code=(
                "import lib.Core exposing [\n"
                "    Model,\n"
                "]\n"
                'import "../../../packages/id-app-kit/package.roc"\n'
                "update = |m, _, _| m\n"
            ),
        )
        write_app(
            self.root,
            "module-import-util-kit",
            category="utility",
            core_code="import id-utility-kit.Util\nupdate = |m, _, _| m\n",
        )
        scan = ux.scan_repo(self.root)
        self.assertEqual(scan["summary"]["kit_credited_apps"], 5)
        self.assertEqual(scan["gaps"]["non_game_missing_help"], [])
        self.assertEqual(scan["gaps"]["non_game_missing_reset"], [])

    def test_oracle_duplicate_write_baseline_exits_2_without_writing(self) -> None:
        """Oracle (#3352): duplicate --write-baseline exits 2 and writes no file."""
        target = self.root / "out.json"
        err = io.StringIO()
        with redirect_stderr(err):
            with self.assertRaises(SystemExit) as ctx:
                ux.main([
                    "--write-baseline",
                    "--write-baseline",
                    "--repo-root",
                    str(self.root),
                    "--baseline",
                    str(target),
                ])
        self.assertEqual(ctx.exception.code, 2)
        self.assertIn("--write-baseline", err.getvalue())
        self.assertFalse(target.exists())

    def test_oracle_ratchet_detects_regression_and_improvement(self) -> None:
        """Oracle: new gap fails check (exit 1); fixed gap passes check (exit 0) and logs improvement."""
        write_app(
            self.root,
            "util-a",
            category="utility",
            core_code='update = |m, _, _| m\n',
        )
        out = io.StringIO()
        with redirect_stdout(out):
            rc = ux.main(["--write-baseline", "--repo-root", str(self.root)])
        self.assertEqual(rc, 0)

        # Pass against identical baseline.
        with redirect_stdout(io.StringIO()):
            self.assertEqual(ux.main(["--check", "--repo-root", str(self.root)]), 0)

        # Add a regressing utility -> exit 1 naming util-b.
        write_app(
            self.root,
            "util-b",
            category="utility",
            core_code="update = |m, _, _| m\n",
        )
        err = io.StringIO()
        with redirect_stdout(io.StringIO()), redirect_stderr(err):
            rc = ux.main(["--check", "--repo-root", str(self.root)])
        self.assertEqual(rc, 1)
        self.assertIn("util-b", err.getvalue())
        self.assertIn("REGRESSION", err.getvalue())

        # Fix both utilities -> exit 0 and report improvements.
        for name in ("util-a", "util-b"):
            write_app(
                self.root,
                name,
                category="utility",
                core_code='update = |m, _, cmd| match cmd { "help" => m "reset" => m _ => m }\n',
            )
        imp_out = io.StringIO()
        with redirect_stdout(imp_out):
            rc = ux.main(["--check", "--repo-root", str(self.root)])
        self.assertEqual(rc, 0)
        self.assertIn("improved", imp_out.getvalue())

    def test_oracle_missing_repo_or_baseline_exit_codes(self) -> None:
        """Oracle: missing apps dir exits 2; missing baseline exits 1."""
        with redirect_stderr(io.StringIO()):
            self.assertEqual(ux.main(["--repo-root", str(self.root / "nope")]), 2)
        with redirect_stderr(io.StringIO()):
            self.assertEqual(ux.main(["--check", "--repo-root", str(self.root)]), 1)


if __name__ == "__main__":
    unittest.main()
