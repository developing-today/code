"""Offline unit tests for scripts/docs-check/issue_map_gen.py."""

from __future__ import annotations

import io
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout

_DOCS_CHECK_DIR = Path(__file__).resolve().parent.parent
if str(_DOCS_CHECK_DIR) not in sys.path:
    sys.path.insert(0, str(_DOCS_CHECK_DIR))

import issue_map_gen  # noqa: E402
from docs_check.markdown_checks import check_mermaid_fences, check_tables  # noqa: E402

_FIXTURE_PATH = Path(__file__).resolve().parent / "fixtures" / "sample_issues.json"


def _run_gen(argv: list[str]) -> tuple[int, str, str]:
    stdout_buf = io.StringIO()
    stderr_buf = io.StringIO()
    with redirect_stdout(stdout_buf), redirect_stderr(stderr_buf):
        rc = issue_map_gen.main(argv)
    return rc, stdout_buf.getvalue(), stderr_buf.getvalue()


class IssueMapGenTests(unittest.TestCase):
    def test_fixture_renders_valid_table_and_mermaid_dag_round_trip(self) -> None:
        rc, out, err = _run_gen(
            [
                "--fixture",
                str(_FIXTURE_PATH),
                "--title",
                "Sample Open Issue Map",
                "--dry-run",
            ]
        )
        self.assertEqual(rc, 0, msg=err)
        self.assertIn("# Sample Open Issue Map", out)
        # Closed issue #17071 must be omitted; open issues sorted numerically.
        self.assertNotIn("#17071", out)
        self.assertIn("#14866", out)
        self.assertIn("#14942", out)
        self.assertIn("#16561", out)
        self.assertIn("#17168", out)
        # Pipe inside title must be escaped so Markdown table remains valid.
        self.assertIn("Fix mcpx e2e leaked child process \\| CI failure", out)
        # Mermaid flowchart TD edges & external blocker stub node.
        self.assertIn("```mermaid\nflowchart TD\n", out)
        self.assertIn("I14866 --> I14942", out)
        self.assertIn("I14942 --> I17168", out)
        self.assertIn("I99999 --> I17168", out)
        self.assertIn('I99999["#99999 (external blocker)"]', out)

        # Round-trip validation through docs_check.markdown_checks!
        self.assertEqual(check_tables(out, "generated.md"), [])
        self.assertEqual(check_mermaid_fences(out, "generated.md"), [])

    def test_label_filtering_and_empty_set(self) -> None:
        rc, out, err = _run_gen(
            [
                "--fixture",
                str(_FIXTURE_PATH),
                "--label",
                "app/fleet",
                "--dry-run",
            ]
        )
        self.assertEqual(rc, 0, msg=err)
        self.assertIn("#14942", out)
        self.assertIn("#17168", out)
        self.assertNotIn("| #16561 |", out)
        self.assertEqual(check_tables(out, "filtered.md"), [])
        self.assertEqual(check_mermaid_fences(out, "filtered.md"), [])

        # Empty label match still produces valid table & Mermaid diagram.
        rc_empty, out_empty, err_empty = _run_gen(
            [
                "--fixture",
                str(_FIXTURE_PATH),
                "--label",
                "app/nonexistent",
                "--dry-run",
            ]
        )
        self.assertEqual(rc_empty, 0, msg=err_empty)
        self.assertIn("0 open issue(s)", out_empty)
        self.assertEqual(check_tables(out_empty, "empty.md"), [])
        self.assertEqual(check_mermaid_fences(out_empty, "empty.md"), [])

    def test_dry_run_does_not_write_and_output_writes_file(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            out_file = Path(tmp) / "sub" / "issue-map.md"
            rc_dry, stdout_dry, err_dry = _run_gen(
                [
                    "--fixture",
                    str(_FIXTURE_PATH),
                    "--output",
                    str(out_file),
                    "--dry-run",
                ]
            )
            self.assertEqual(rc_dry, 0, msg=err_dry)
            self.assertFalse(out_file.exists())
            self.assertIn("flowchart TD", stdout_dry)

            rc_write, stdout_write, err_write = _run_gen(
                [
                    "--fixture",
                    str(_FIXTURE_PATH),
                    "--output",
                    str(out_file),
                ]
            )
            self.assertEqual(rc_write, 0, msg=err_write)
            self.assertEqual(stdout_write, "")
            self.assertTrue(out_file.is_file())
            self.assertEqual(out_file.read_text(encoding="utf-8"), stdout_dry)

    def test_adversarial_title_unbalanced_backtick_pipes_and_backslashes_round_trip(
        self,
    ) -> None:
        import json

        adv_issues = [
            {
                "number": 10,
                "title": 'Fix `a|b` "quoted" [brackets]\nnewline | pipe',
                "state": "OPEN",
                "labels": ["status/blocked", "priority/high"],
                "blocked_by": [10, 20, 99999],
            },
            {
                "number": 20,
                "title": "Cycle peer | with `unclosed backtick and | pipe",
                "state": "OPEN",
                "labels": ["priority/critical"],
                "blocked_by": [10],
            },
            {
                "number": 30,
                "title": "Backslash pipe \\| and trailing backslash\\",
                "state": "OPEN",
                "labels": ["priority/normal"],
                "blocked_by": [],
            },
            {
                "number": 40,
                "title": "Unbalanced tick `in title AND code label",
                "state": "OPEN",
                "labels": ["status/`code`", "priority/low"],
                "blocked_by": [],
            },
            {
                "number": 50,
                "title": "Unbalanced tick `foo in title",
                "state": "OPEN",
                "labels": ["status/`bar", "priority/low"],
                "blocked_by": [],
            },
        ]
        with tempfile.TemporaryDirectory() as tmp:
            fixture = Path(tmp) / "adv.json"
            fixture.write_text(json.dumps(adv_issues), encoding="utf-8")
            rc, out, err = _run_gen(["--fixture", str(fixture), "--dry-run"])
            self.assertEqual(rc, 0, msg=err)
            self.assertEqual(check_tables(out, "generated.md"), [], msg=out)
            self.assertEqual(check_mermaid_fences(out, "generated.md"), [], msg=out)
            # H2: trailing backslash must never escape closing quote in Mermaid labels.
            self.assertNotIn('\\"]', out, msg=out)
            self.assertIn(
                'I30["#30 Backslash pipe // and trailing backslash/"]',
                out,
                msg=out,
            )

    def test_repo_slug_validation_strict(self) -> None:
        from docs_check.graphql_dag import fetch_live_issues

        script = _DOCS_CHECK_DIR / "issue_map_gen.py"
        invalid_repos = (
            "invalid",
            "/missing-owner",
            "owner/",
            "a/b/c",
            "owner/repo/extra",
            "",
            "bad repo/name",
            "owner/bad repo",
            "owner /repo",
            "owner/ repo",
            "owner/\tname",
            " owner/name",
            "owner/name ",
            "owner/name\n",
        )
        for bad_repo in invalid_repos:
            proc = subprocess.run(
                [
                    sys.executable,
                    "-B",
                    str(script),
                    "--repo",
                    bad_repo,
                    "--fixture",
                    str(_FIXTURE_PATH),
                    "--dry-run",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(
                proc.returncode,
                2,
                msg=f"Expected exit 2 for --repo {bad_repo!r}, got {proc.returncode}: {proc.stderr}",
            )
            with self.assertRaises(
                ValueError, msg=f"fetch_live_issues accepted {bad_repo!r}"
            ):
                fetch_live_issues(bad_repo)

        for good_repo in ("developing-today/code", "owner_1/repo.name-2"):
            rc, out, err = _run_gen(
                [
                    "--repo",
                    good_repo,
                    "--fixture",
                    str(_FIXTURE_PATH),
                    "--dry-run",
                ]
            )
            self.assertEqual(
                rc, 0, msg=f"Expected exit 0 for --repo {good_repo!r}: {err}"
            )
            self.assertIn(f"Repository: `{good_repo}`", out)

    def test_cli_strict_3352_unknown_flag_and_positional_exit_2(self) -> None:
        script = _DOCS_CHECK_DIR / "issue_map_gen.py"
        for bad_args in (
            ["--bogus-flag"],
            ["unexpected-arg"],
            ["--repo", "invalid"],
            ["--repo", "/missing-owner"],
            ["--repo", "a/b/c"],
        ):
            proc = subprocess.run(
                [sys.executable, "-B", str(script), *bad_args],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(
                proc.returncode,
                2,
                msg=f"Expected exit 2 for {bad_args}, got {proc.returncode}: {proc.stderr}",
            )


if __name__ == "__main__":
    unittest.main()
