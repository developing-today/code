"""Unit and synthetic-repo tests for scripts/docs-check/check_books.py."""

from __future__ import annotations

import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout

_DOCS_CHECK_DIR = Path(__file__).resolve().parent.parent
if str(_DOCS_CHECK_DIR) not in sys.path:
    sys.path.insert(0, str(_DOCS_CHECK_DIR))

import check_books  # noqa: E402
from docs_check.books import BOOKS  # noqa: E402


_ATLAS_SECTION_FIXTURE = (
    "<!-- atlas-search-section r1 -->\n"
    "\n"
    "## Search Atlas before re-deriving\n"
    "\n"
    "Fixture body.\n"
    "\n"
    "<!-- /atlas-search-section -->\n"
)


def _create_synthetic_repo(base: Path) -> Path:
    """Create a minimal valid 7-book repository fixture passing all 10 checks."""
    for spec in BOOKS:
        book_root = base / spec.root_rel
        src_dir = book_root / spec.default_src
        src_dir.mkdir(parents=True, exist_ok=True)

        (book_root / "book.toml").write_text(
            f'[book]\ntitle = "{spec.slug}"\nsrc = "{spec.default_src}"\n\n'
            "[build]\ncreate-missing = false\n",
            encoding="utf-8",
        )

        extra_drafts = ""
        if spec.slug == "mcpx":
            extra_drafts = "- [Draft Empty]()\n- [Draft Angle](<>)\n"

        (src_dir / "SUMMARY.md").write_text(
            "# Summary\n\n"
            "<!-- metadata comment -->\n\n"
            "- [Overview](index.md)\n"
            "- [Guide](guide.md)\n"
            f"{extra_drafts}",
            encoding="utf-8",
        )

        if spec.slug == "mcpx":
            (src_dir / "story.md").write_text(
                "# mcpx Story\n\n## Operator and contributor contract (DOC-01)\n\nContract body.\n",
                encoding="utf-8",
            )
            os.symlink("docs/story.md", book_root / "README.md")
        else:
            (book_root / "README.md").write_text(
                f"# {spec.slug} README\n\nTop-level readme.\n",
                encoding="utf-8",
            )

        (src_dir / "index.md").write_text(
            "# Overview\n\n"
            "See [Guide](guide.md#details), [Same-file](#overview), and [Repo README](../README.md).\n\n"
            "Cross-book links: [MCPX](https://developing-today.github.io/code/guide.html), "
            "[MCPX Twins](https://developing-today.github.io/code/llms.txt), "
            "[TOC](https://developing-today.github.io/code/toc-6eaa30d6.js), "
            "[Fleet](https://developing-today.github.io/code/fleet/index.html), "
            "[PM](https://developing-today.github.io/code/pm/guide.html).\n",
            encoding="utf-8",
        )

        (src_dir / "guide.md").write_text(
            "# Guide\n\n"
            "## Details\n\n"
            "| Key | Value |\n"
            "| --- | --- |\n"
            "| `a | b` | escaped \\| pipe |\n\n"
            "```text\n"
            "| not | a | table | row |\n"
            "```\n\n"
            "```mermaid\n"
            "%% leading comment\n"
            "flowchart TD\n"
            '    A["Start"] --> B["End"]\n'
            "```\n",
            encoding="utf-8",
        )

    # Standalone Bedside work graph
    bedside_dir = base / "pkgs/bedside-and-away"
    bedside_dir.mkdir(parents=True, exist_ok=True)
    (bedside_dir / "WORK-GRAPH.md").write_text(
        "# Work Graph\n\n```mermaid\nflowchart LR\n    X --> Y\n```\n",
        encoding="utf-8",
    )

    # Single canonical priority playbook
    agents_dir = base / "doc/agents"
    agents_dir.mkdir(parents=True, exist_ok=True)
    (agents_dir / "priority-playbook.md").write_text(
        "# Priority Playbook\n\nCanonical playbook.\n",
        encoding="utf-8",
    )

    # Canonical atlas-search section plus the fleet-operations skill copy
    (agents_dir / "atlas-search.md").write_text(
        _ATLAS_SECTION_FIXTURE,
        encoding="utf-8",
    )
    skill_dir = base / ".agents/skills/fleet-operations"
    skill_dir.mkdir(parents=True, exist_ok=True)
    (skill_dir / "SKILL.md").write_text(
        "# Fleet operations\n\n" + _ATLAS_SECTION_FIXTURE,
        encoding="utf-8",
    )

    return base


def _run_cli(argv: list[str]) -> tuple[int, str, str]:
    stdout_buf = io.StringIO()
    stderr_buf = io.StringIO()
    with redirect_stdout(stdout_buf), redirect_stderr(stderr_buf):
        rc = check_books.main(argv)
    return rc, stdout_buf.getvalue(), stderr_buf.getvalue()


class CheckBooksTests(unittest.TestCase):
    def test_synthetic_repo_passes_all_10_checks(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = _create_synthetic_repo(Path(tmp))
            rc, out, err = _run_cli(["--repo-root", str(repo), "--json"])
            self.assertEqual(rc, 0, msg=f"stderr={err}\nstdout={out}")
            payload = json.loads(out)
            self.assertTrue(payload["ok"])
            self.assertEqual(payload["error_count"], 0)
            self.assertEqual(len(payload["books_checked"]), 7)
            self.assertEqual(payload["chapters_checked"], 14)

    def test_rejects_create_missing_true_or_absent(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = _create_synthetic_repo(Path(tmp))
            (repo / "pkgs/lab/book.toml").write_text(
                '[book]\ntitle = "lab"\nsrc = "book"\n\n[build]\ncreate-missing = true\n',
                encoding="utf-8",
            )
            rc, out, _ = _run_cli(["--repo-root", str(repo), "--book", "lab", "--json"])
            self.assertEqual(rc, 1)
            payload = json.loads(out)
            self.assertTrue(
                any(e["check"] == "create-missing" for e in payload["errors"])
            )

    def test_rejects_missing_summary_target_and_escape(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = _create_synthetic_repo(Path(tmp))
            (repo / "pkgs/atlas-search/book/SUMMARY.md").write_text(
                "# Summary\n\n"
                "- [Overview](index.md)\n"
                "- [Missing](does-not-exist.md)\n"
                "- [Escape](../README.md)\n",
                encoding="utf-8",
            )
            rc, out, _ = _run_cli(
                ["--repo-root", str(repo), "--book", "atlas", "--json"]
            )
            self.assertEqual(rc, 1)
            checks = [
                e for e in json.loads(out)["errors"] if e["check"] == "summary-links"
            ]
            self.assertEqual(len(checks), 2)

    def test_rejects_h1_summary_mismatch(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = _create_synthetic_repo(Path(tmp))
            (repo / "pkgs/fleet/book/guide.md").write_text(
                "# Wrong Title\n\n## Details\n",
                encoding="utf-8",
            )
            rc, out, _ = _run_cli(
                ["--repo-root", str(repo), "--book", "fleet", "--json"]
            )
            self.assertEqual(rc, 1)
            payload = json.loads(out)
            self.assertTrue(any(e["check"] == "h1-summary" for e in payload["errors"]))

    def test_rejects_broken_relative_link_escape_and_fragment(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = _create_synthetic_repo(Path(tmp))
            (repo / "pkgs/id/book/index.md").write_text(
                "# Overview\n\n"
                "Broken file: [Nope](nope.md)\n"
                "Bad fragment: [Bad](guide.md#nonexistent-anchor)\n"
                "Bad self anchor: [Self](#missing-heading)\n"
                "Escape repo root: [Escape](../../../../../../etc/passwd.md)\n",
                encoding="utf-8",
            )
            rc, out, _ = _run_cli(["--repo-root", str(repo), "--book", "id", "--json"])
            self.assertEqual(rc, 1)
            rel_errs = [
                e for e in json.loads(out)["errors"] if e["check"] == "relative-links"
            ]
            self.assertEqual(len(rel_errs), 4, msg=rel_errs)

    def test_rejects_forbidden_and_unmapped_cross_book_urls(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = _create_synthetic_repo(Path(tmp))
            (repo / "pkgs/code-book/book/index.md").write_text(
                "# Overview\n\n"
                "- [Bad mcpx](https://developing-today.github.io/code/mcpx/index.html)\n"
                "- [Bad code-book](https://developing-today.github.io/code/code-book/index.html)\n"
                "- [Bad pm-stack](https://developing-today.github.io/code/pm-stack/index.html)\n"
                "- [404 page](https://developing-today.github.io/code/fleet/does-not-exist.html)\n"
                "- Ignored inline code: `https://developing-today.github.io/code/mcpx/ignored.html`\n",
                encoding="utf-8",
            )
            rc, out, _ = _run_cli(
                ["--repo-root", str(repo), "--book", "code-book", "--json"]
            )
            self.assertEqual(rc, 1)
            url_errs = [
                e for e in json.loads(out)["errors"] if e["check"] == "cross-book-urls"
            ]
            self.assertEqual(len(url_errs), 4, msg=url_errs)

    def test_rejects_malformed_tables_and_respects_fences_and_backticks(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = _create_synthetic_repo(Path(tmp))
            (repo / "pm-stack/book/guide.md").write_text(
                "# Guide\n\n"
                "## Details\n\n"
                "| Col A | Col B |\n"
                "| --- | --- |\n"
                "| ok | `a | b | c` |\n"
                "| too | many | cols |\n",
                encoding="utf-8",
            )
            rc, out, _ = _run_cli(
                ["--repo-root", str(repo), "--book", "pm-stack", "--json"]
            )
            self.assertEqual(rc, 1)
            table_errs = [
                e for e in json.loads(out)["errors"] if e["check"] == "tables"
            ]
            self.assertEqual(len(table_errs), 1, msg=table_errs)
            self.assertEqual(table_errs[0]["line"], 8)

    def test_rejects_non_md_relative_escape_and_absolute_filesystem_link(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = _create_synthetic_repo(Path(tmp))
            (repo / "pkgs/code-book/book/index.md").write_text(
                "# Overview\n\n"
                "Valid non-md relative link: [Config](../book.toml)\n"
                "Escape non-md: [escape](../../../../../../etc/passwd)\n"
                "Absolute non-md: [abs](/etc/passwd)\n",
                encoding="utf-8",
            )
            rc, out, _ = _run_cli(
                ["--repo-root", str(repo), "--book", "code-book", "--json"]
            )
            self.assertEqual(rc, 1)
            rel_errs = [
                e for e in json.loads(out)["errors"] if e["check"] == "relative-links"
            ]
            self.assertEqual(len(rel_errs), 2, msg=rel_errs)
            self.assertTrue(
                any("escapes repository root" in e["message"] for e in rel_errs)
            )
            self.assertTrue(
                any("Absolute filesystem link" in e["message"] for e in rel_errs)
            )

    def test_rejects_null_byte_in_link_target_without_crashing(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = _create_synthetic_repo(Path(tmp))
            (repo / "pkgs/code-book/book/index.md").write_text(
                "# Overview\n\nNull byte link: [bad](foo%00bar.md)\n",
                encoding="utf-8",
            )
            (repo / "pkgs/atlas-search/book/SUMMARY.md").write_text(
                "# Summary\n\n- [Overview](index.md)\n- [Null](bad%00chap.md)\n",
                encoding="utf-8",
            )
            rc, out, _ = _run_cli(
                [
                    "--repo-root",
                    str(repo),
                    "--book",
                    "code-book",
                    "--book",
                    "atlas",
                    "--json",
                ]
            )
            self.assertEqual(rc, 1)
            errors = json.loads(out)["errors"]
            rel_errs = [e for e in errors if e["check"] == "relative-links"]
            sum_errs = [e for e in errors if e["check"] == "summary-links"]
            self.assertEqual(len(rel_errs), 1, msg=errors)
            self.assertIn("null byte", rel_errs[0]["message"].lower())
            self.assertEqual(len(sum_errs), 1, msg=errors)
            self.assertIn("null byte", sum_errs[0]["message"].lower())

    def test_table_cell_with_unbalanced_backtick_passes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = _create_synthetic_repo(Path(tmp))
            (repo / "pm-stack/book/guide.md").write_text(
                "# Guide\n\n"
                "## Details\n\n"
                "| Issue | Title | Status / Priority | Blocked By |\n"
                "| --- | --- | --- | --- |\n"
                "| #10 | Fix `a\\|b` inline code | status/blocked | #20 |\n"
                "| #20 | Cycle peer \\| with `unclosed backtick and \\| pipe | open | #10 |\n"
                "| #30 | Trailing backslash foo\\\\ | open | — |\n",
                encoding="utf-8",
            )
            rc, out, _ = _run_cli(
                ["--repo-root", str(repo), "--book", "pm-stack", "--json"]
            )
            self.assertEqual(rc, 0, msg=out)
            self.assertEqual(json.loads(out)["error_count"], 0)

    def test_rejects_unclosed_empty_and_invalid_mermaid_fences(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = _create_synthetic_repo(Path(tmp))
            (repo / "pkgs/lab/book/guide.md").write_text(
                "# Guide\n\n"
                "## Details\n\n"
                "```mermaid\n"
                "%% only comment\n"
                "```\n\n"
                "```mermaid\n"
                "notADiagramType TD\n"
                "    A --> B\n"
                "```\n\n"
                "~~~mermaid\n"
                "flowchart TD\n"
                "    A --> B\n",
                encoding="utf-8",
            )
            rc, out, _ = _run_cli(["--repo-root", str(repo), "--book", "lab", "--json"])
            self.assertEqual(rc, 1)
            m_errs = [e for e in json.loads(out)["errors"] if e["check"] == "mermaid"]
            self.assertEqual(len(m_errs), 3, msg=m_errs)

    def test_mcpx_readme_front_door_and_symlink_and_doc01(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = _create_synthetic_repo(Path(tmp))
            readme = repo / "pkgs/mcpx/README.md"

            # Upstream #17441 non-empty regular file passes when docs/story.md has DOC-01
            readme.unlink()
            readme.write_text("# mcpx\n\nFront door README.\n", encoding="utf-8")
            rc, out, _ = _run_cli(["--repo-root", str(repo), "--json"])
            self.assertEqual(rc, 0, msg=out)

            # Empty regular file fails
            readme.write_text("   \n", encoding="utf-8")
            rc, out, _ = _run_cli(["--repo-root", str(repo), "--json"])
            self.assertEqual(rc, 1)
            self.assertTrue(
                any(
                    e["check"] == "mcpx-readme-symlink"
                    for e in json.loads(out)["errors"]
                )
            )

            # Missing README fails
            readme.unlink()
            rc, out, _ = _run_cli(["--repo-root", str(repo), "--json"])
            self.assertEqual(rc, 1)
            self.assertTrue(
<<<<<<< HEAD
                any(e["check"] == "mcpx-readme-symlink" for e in json.loads(out)["errors"])
=======
                any(
                    e["check"] == "mcpx-readme-symlink"
                    for e in json.loads(out)["errors"]
                )
>>>>>>> origin/main
            )

            # Wrong symlink target fails
            os.symlink("docs/index.md", readme)
            rc, out, _ = _run_cli(["--repo-root", str(repo), "--json"])
            self.assertEqual(rc, 1)
            errs = [
                e
                for e in json.loads(out)["errors"]
                if e["check"] == "mcpx-readme-symlink"
            ]
            self.assertGreaterEqual(len(errs), 1)

            # Broken symlink fails
            readme.unlink()
            os.symlink("docs/missing.md", readme)
            rc, out, _ = _run_cli(["--repo-root", str(repo), "--json"])
            self.assertEqual(rc, 1)
<<<<<<< HEAD
            errs = [e for e in json.loads(out)["errors"] if e["check"] == "mcpx-readme-symlink"]
=======
            errs = [
                e
                for e in json.loads(out)["errors"]
                if e["check"] == "mcpx-readme-symlink"
            ]
>>>>>>> origin/main
            self.assertGreaterEqual(len(errs), 1)

            # Valid symlink, missing DOC-01 in docs/story.md fails
            readme.unlink()
            os.symlink("docs/story.md", readme)
            (repo / "pkgs/mcpx/docs/story.md").write_text(
                "# mcpx Story\n", encoding="utf-8"
            )
            rc, out, _ = _run_cli(["--repo-root", str(repo), "--json"])
            self.assertEqual(rc, 1)
            self.assertTrue(
                any("DOC-01" in e["message"] for e in json.loads(out)["errors"])
            )

            # Regular file README, missing DOC-01 in docs/story.md still fails
            readme.unlink()
            readme.write_text("# mcpx\n\nFront door README.\n", encoding="utf-8")
            rc, out, _ = _run_cli(["--repo-root", str(repo), "--json"])
            self.assertEqual(rc, 1)
            self.assertTrue(
                any("DOC-01" in e["message"] for e in json.loads(out)["errors"])
            )

    def test_broken_and_repo_escaping_md_symlinks_emit_findings_not_crash(self) -> None:
<<<<<<< HEAD
        with tempfile.TemporaryDirectory() as tmp, tempfile.TemporaryDirectory() as outside:
=======
        with (
            tempfile.TemporaryDirectory() as tmp,
            tempfile.TemporaryDirectory() as outside,
        ):
>>>>>>> origin/main
            repo = _create_synthetic_repo(Path(tmp))
            external_md = Path(outside) / "secret.md"
            external_md.write_text("# Outside\n", encoding="utf-8")

            # 1. Broken .md symlink inside book src dir
            broken = repo / "pkgs/lab/book/broken_sym.md"
            os.symlink("does_not_exist.md", broken)

            # 2. Repo-escaping .md symlink inside book src dir
            escaping = repo / "pkgs/lab/book/escaping_sym.md"
            os.symlink(str(external_md), escaping)

<<<<<<< HEAD
            rc, out, err = _run_cli(["--repo-root", str(repo), "--book", "lab", "--json"])
=======
            rc, out, err = _run_cli(
                ["--repo-root", str(repo), "--book", "lab", "--json"]
            )
>>>>>>> origin/main
            self.assertEqual(rc, 1, msg=f"stderr={err}\nstdout={out}")
            payload = json.loads(out)
            sym_errs = [e for e in payload["errors"] if e["check"] == "broken-symlink"]
            self.assertEqual(len(sym_errs), 2, msg=payload["errors"])
            self.assertTrue(
                any("broken_sym.md" in e["path"] for e in sym_errs), msg=sym_errs
            )
            self.assertTrue(
                any("escapes repository root" in e["message"] for e in sym_errs),
                msg=sym_errs,
            )

<<<<<<< HEAD
    def test_symlink_loops_and_invalid_utf8_emit_findings_without_traceback(self) -> None:
=======
    def test_symlink_loops_and_invalid_utf8_emit_findings_without_traceback(
        self,
    ) -> None:
>>>>>>> origin/main
        with tempfile.TemporaryDirectory() as tmp:
            repo = _create_synthetic_repo(Path(tmp))
            lab_dir = repo / "pkgs/lab/book"

            # 1. Self-loop symlink (ELOOP -> RuntimeError in Python 3.12 Path.resolve)
            self_loop = lab_dir / "self_loop.md"
            os.symlink("self_loop.md", self_loop)

            # 2. Mutual symlink loop (loop_a.md <-> loop_b.md)
            loop_a = lab_dir / "loop_a.md"
            loop_b = lab_dir / "loop_b.md"
            os.symlink("loop_b.md", loop_a)
            os.symlink("loop_a.md", loop_b)

            # 3. Invalid UTF-8 .md file
            bad_utf8 = lab_dir / "bad_utf8.md"
            bad_utf8.write_bytes(b"\xff\xfe# Not UTF-8\n")

            # Verify human CLI output exits 1 with structured ERRORs and zero tracebacks
            rc_h, out_h, err_h = _run_cli(["--repo-root", str(repo), "--book", "lab"])
            self.assertEqual(rc_h, 1, msg=f"stdout={out_h}\nstderr={err_h}")
            self.assertNotIn("Traceback", err_h)
            self.assertNotIn("Traceback", out_h)
            self.assertIn("ERROR ", err_h)

            # Verify --json CLI output exits 1 with valid JSON and zero tracebacks
            rc_j, out_j, err_j = _run_cli(
                ["--repo-root", str(repo), "--book", "lab", "--json"]
            )
            self.assertEqual(rc_j, 1, msg=f"stdout={out_j}\nstderr={err_j}")
            self.assertNotIn("Traceback", err_j)
            payload = json.loads(out_j)
            self.assertFalse(payload["ok"])
            sym_errs = [e for e in payload["errors"] if e["check"] == "broken-symlink"]
            self.assertGreaterEqual(len(sym_errs), 4, msg=payload["errors"])
            paths = {e["path"] for e in sym_errs}
            for name in ("self_loop.md", "loop_a.md", "loop_b.md", "bad_utf8.md"):
                self.assertTrue(
                    any(name in p for p in paths),
                    msg=f"Expected finding for {name}, got {paths}",
                )

            # 4. SUMMARY.md pointing to a symlink loop also emits finding cleanly
            (lab_dir / "SUMMARY.md").write_text(
                "# Summary\n\n- [Lab Overview](index.md)\n- [Loop](self_loop.md)\n",
                encoding="utf-8",
            )
            rc_s, out_s, err_s = _run_cli(
                ["--repo-root", str(repo), "--book", "lab", "--json"]
            )
            self.assertEqual(rc_s, 1, msg=f"stdout={out_s}\nstderr={err_s}")
            self.assertNotIn("Traceback", err_s)
            payload_s = json.loads(out_s)
            self.assertTrue(
                any(e["check"] == "summary-links" for e in payload_s["errors"]),
                msg=payload_s["errors"],
            )

<<<<<<< HEAD
    def test_mcpx_readme_symlink_loop_and_unreadable_story_emit_findings_not_crash(self) -> None:
=======
    def test_mcpx_readme_symlink_loop_and_unreadable_story_emit_findings_not_crash(
        self,
    ) -> None:
>>>>>>> origin/main
        with tempfile.TemporaryDirectory() as tmp:
            repo = _create_synthetic_repo(Path(tmp))
            readme = repo / "pkgs/mcpx/README.md"
            story = repo / "pkgs/mcpx/docs/story.md"

            # 1. README.md self-loop symlink (ELOOP)
            readme.unlink()
            os.symlink("README.md", readme)
<<<<<<< HEAD
            rc, out, err = _run_cli(["--repo-root", str(repo), "--book", "mcpx", "--json"])
=======
            rc, out, err = _run_cli(
                ["--repo-root", str(repo), "--book", "mcpx", "--json"]
            )
>>>>>>> origin/main
            self.assertEqual(rc, 1, msg=f"stdout={out}\nstderr={err}")
            self.assertNotIn("Traceback", err)
            payload = json.loads(out)
            self.assertTrue(
                any(e["check"] == "mcpx-readme-symlink" for e in payload["errors"]),
                msg=payload["errors"],
            )

<<<<<<< HEAD
            # Restore valid README, then make story.md unreadable (chmod 000)
            readme.unlink()
            readme.write_text("# mcpx\n", encoding="utf-8")
            try:
                story.chmod(0o000)
                rc2, out2, err2 = _run_cli(
                    ["--repo-root", str(repo), "--book", "mcpx", "--json"]
                )
                self.assertEqual(rc2, 1, msg=f"stdout={out2}\nstderr={err2}")
                self.assertNotIn("Traceback", err2)
                payload2 = json.loads(out2)
                self.assertTrue(
                    any("story.md" in e["path"] for e in payload2["errors"]),
                    msg=payload2["errors"],
                )
            finally:
                story.chmod(0o644)
=======
            # Restore valid README, then make story.md unreadable (chmod 000).
            # uid 0 ignores permission bits, so this leg cannot be exercised
            # as root (the fleet dispatch runner runs as uid 0) — it is
            # guarded on euid and still runs for non-root users (#19083).
            readme.unlink()
            readme.write_text("# mcpx\n", encoding="utf-8")
            if os.geteuid() != 0:
                try:
                    story.chmod(0o000)
                    rc2, out2, err2 = _run_cli(
                        ["--repo-root", str(repo), "--book", "mcpx", "--json"]
                    )
                    self.assertEqual(rc2, 1, msg=f"stdout={out2}\nstderr={err2}")
                    self.assertNotIn("Traceback", err2)
                    payload2 = json.loads(out2)
                    self.assertTrue(
                        any("story.md" in e["path"] for e in payload2["errors"]),
                        msg=payload2["errors"],
                    )
                finally:
                    story.chmod(0o644)
>>>>>>> origin/main

            # Invalid UTF-8 in story.md also emits structured finding cleanly
            story.write_bytes(b"\xff\xfe# Bad Story\n")
            rc3, out3, err3 = _run_cli(
                ["--repo-root", str(repo), "--book", "mcpx", "--json"]
            )
            self.assertEqual(rc3, 1, msg=f"stdout={out3}\nstderr={err3}")
            self.assertNotIn("Traceback", err3)
            payload3 = json.loads(out3)
            self.assertTrue(
                any("story.md" in e["path"] for e in payload3["errors"]),
                msg=payload3["errors"],
            )

    def test_rejects_duplicate_or_missing_priority_playbook(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = _create_synthetic_repo(Path(tmp))
            dup = repo / "doc/agents/p0-p3-priority-playbook.md"
            dup.write_text("# Duplicate\n", encoding="utf-8")
            rc, out, _ = _run_cli(["--repo-root", str(repo), "--json"])
            self.assertEqual(rc, 1)
            self.assertTrue(
                any(
                    e["check"] == "single-priority-playbook"
                    for e in json.loads(out)["errors"]
                )
            )

            dup.unlink()
            (repo / "doc/agents/priority-playbook.md").unlink()
            rc, out, _ = _run_cli(["--repo-root", str(repo), "--json"])
            self.assertEqual(rc, 1)
            self.assertTrue(
                any(
                    e["check"] == "single-priority-playbook"
                    for e in json.loads(out)["errors"]
                )
            )

    def test_rejects_drifted_stale_or_missing_atlas_search_section(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = _create_synthetic_repo(Path(tmp))
            skill = repo / ".agents/skills/fleet-operations/SKILL.md"

            # A copy whose text differs from the canonical section drifts.
            skill.write_text(
                "# Fleet operations\n\n"
                + _ATLAS_SECTION_FIXTURE.replace("Fixture body.", "Edited copy."),
                encoding="utf-8",
            )
            rc, out, _ = _run_cli(["--repo-root", str(repo), "--json"])
            self.assertEqual(rc, 1)
            self.assertTrue(
                any(
                    e["check"] == "atlas-search-section"
                    for e in json.loads(out)["errors"]
                )
            )

            # A copy at an older revision is stale even if its text is
            # otherwise the old canonical text.
            skill.write_text(
                "# Fleet operations\n\n"
                + _ATLAS_SECTION_FIXTURE.replace("r1 -->", "r0 -->"),
                encoding="utf-8",
            )
            rc, out, _ = _run_cli(["--repo-root", str(repo), "--json"])
            self.assertEqual(rc, 1)
            self.assertTrue(
                any(
                    e["check"] == "atlas-search-section"
                    for e in json.loads(out)["errors"]
                )
            )

            # The named skill surface must carry a copy at all.
            skill.write_text("# Fleet operations\n", encoding="utf-8")
            rc, out, _ = _run_cli(["--repo-root", str(repo), "--json"])
            self.assertEqual(rc, 1)
            self.assertTrue(
                any(
                    e["check"] == "atlas-search-section"
                    for e in json.loads(out)["errors"]
                )
            )

            # And the canonical file itself is required.
            skill.write_text(
                "# Fleet operations\n\n" + _ATLAS_SECTION_FIXTURE,
                encoding="utf-8",
            )
            (repo / "doc/agents/atlas-search.md").unlink()
            rc, out, _ = _run_cli(["--repo-root", str(repo), "--json"])
            self.assertEqual(rc, 1)
            self.assertTrue(
                any(
                    e["check"] == "atlas-search-section"
                    for e in json.loads(out)["errors"]
                )
            )

    def test_atlas_search_design_note_mention_is_not_a_copy(self) -> None:
        # The #9101 design note shows the opening marker on its own
        # (its section 2) before quoting the full section (section
        # 3). The mention must not pair with the real section's
        # closing marker: the file's only complete section is the
        # verbatim one, so the repo passes.
        with tempfile.TemporaryDirectory() as tmp:
            repo = _create_synthetic_repo(Path(tmp))
            note = repo / "doc/design-note.md"
            note.write_text(
                "# Design\n\nThe marker is:\n\n```\n<!-- atlas-search-section r1 -->\n```\n\n"
                "The section itself:\n\n```markdown\n"
                + _ATLAS_SECTION_FIXTURE
                + "```\n",
                encoding="utf-8",
            )
            rc, out, err = _run_cli(["--repo-root", str(repo), "--json"])
            self.assertEqual(rc, 0, msg=f"stderr={err}\nstdout={out}")

    def test_atlas_search_prose_closing_mention_is_not_a_copy(self) -> None:
        # The #9101 design note also names the CLOSING marker in
        # backticks in its copy rules, between the fenced opening
        # example and the real section. A marker counts only as a
        # whole line, so that prose mention must not pair with the
        # example opening and read as a short, drifted copy: the
        # file's only complete section is the verbatim one, so the
        # repo passes. (Regression: the live note failed the live
        # check on exactly this pairing.)
        with tempfile.TemporaryDirectory() as tmp:
            repo = _create_synthetic_repo(Path(tmp))
            note = repo / "doc/design-note.md"
            note.write_text(
                "# Design\n\nThe marker is:\n\n```\n<!-- atlas-search-section r1 -->\n```\n\n"
                "- Every surface carries the text between the marker and `<!-- /atlas-search-section -->` **verbatim**.\n\n"
                "The section itself:\n\n" + _ATLAS_SECTION_FIXTURE,
                encoding="utf-8",
            )
            rc, out, err = _run_cli(["--repo-root", str(repo), "--json"])
            self.assertEqual(rc, 0, msg=f"stderr={err}\nstdout={out}")

    def test_malformed_table_separator_caught(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = _create_synthetic_repo(Path(tmp))
            (repo / "pkgs/atlas-search/book/guide.md").write_text(
                "# Guide\n\n## Details\n\n| A | B |\n| --- | === |\n| 1 | 2 |\n",
                encoding="utf-8",
            )
            rc, out, _ = _run_cli(
                ["--repo-root", str(repo), "--book", "atlas", "--json"]
            )
            self.assertEqual(rc, 1)
            table_errs = [
                e for e in json.loads(out)["errors"] if e["check"] == "tables"
            ]
            self.assertEqual(len(table_errs), 1, msg=table_errs)

    def test_strict_no_baseline_and_skip_repo_invariants(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = _create_synthetic_repo(Path(tmp))
            # Introduce exact allowlisted mcpx index.md HTML hero (no Markdown H1).
            (repo / "pkgs/mcpx/docs/SUMMARY.md").write_text(
                "# Summary\n\n- [mcpx](index.md)\n- [Guide](guide.md)\n",
                encoding="utf-8",
            )
            (repo / "pkgs/mcpx/docs/index.md").write_text(
                '<h1 class="mcpx-display">Hero</h1>\n',
                encoding="utf-8",
            )
            rc_default, out_default, _ = _run_cli(["--repo-root", str(repo), "--json"])
            self.assertEqual(rc_default, 0, msg=out_default)
            self.assertEqual(json.loads(out_default)["baseline_note_count"], 1)

            rc_strict, out_strict, _ = _run_cli(
                ["--repo-root", str(repo), "--strict-no-baseline", "--json"]
            )
            self.assertEqual(rc_strict, 1, msg=out_strict)
            self.assertTrue(
                any(
                    e["check"] == "h1-summary" for e in json.loads(out_strict)["errors"]
                )
            )

            # Removing repo-wide invariants fails normally, passes with --skip-repo-invariants.
            (repo / "doc/agents/priority-playbook.md").unlink()
            rc_fail, _, _ = _run_cli(["--repo-root", str(repo), "--json"])
            self.assertEqual(rc_fail, 1)
            rc_skip, out_skip, _ = _run_cli(
                ["--repo-root", str(repo), "--skip-repo-invariants", "--json"]
            )
            self.assertEqual(rc_skip, 0, msg=out_skip)

    def test_cli_strict_3352_unknown_flag_and_positional_exit_2(self) -> None:
        script = _DOCS_CHECK_DIR / "check_books.py"
        for bad_args in (["--unknown-flag"], ["stray-positional"], ["--book", "bogus"]):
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

    def test_live_repository_passes_with_zero_errors(self) -> None:
        repo_root = _DOCS_CHECK_DIR.parent.parent
        rc, out, err = _run_cli(["--repo-root", str(repo_root), "--json"])
        self.assertEqual(rc, 0, msg=f"Live repo check failed:\n{out}\n{err}")
        payload = json.loads(out)
        self.assertTrue(payload["ok"])
        self.assertEqual(payload["error_count"], 0)
        self.assertEqual(len(payload["books_checked"]), 7)


if __name__ == "__main__":
    unittest.main()
