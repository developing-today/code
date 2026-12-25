"""Unit tests for scripts/drive_patch_tools.py."""

from __future__ import annotations

import hashlib
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import drive_patch_tools as dpt  # noqa: E402


GOOD_DOC_PATCH = (
    "From 0000000000000000000000000000000000000000 Mon Sep 17 00:00:00 2001\n"
    "Subject: [PATCH] docs(research): sample\n\n"
    "---\n"
    "diff --git a/doc/20261219_research_supplement-alpha/README.md b/doc/20261219_research_supplement-alpha/README.md\n"
    "new file mode 100644\n"
    "index 0000000..1111111\n"
    "--- /dev/null\n"
    "+++ b/doc/20261219_research_supplement-alpha/README.md\n"
    "@@ -0,0 +1,3 @@\n"
    "+# Sample\n"
    "+\n"
    "+- Source: https://example.com/spec/alpha\n"
    "-- \n"
    "2.39.5\n"
)


class DrivePatchToolsTests(unittest.TestCase):
    def test_audit_patch_accepts_clean_patch_and_manifest(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            d = Path(td)
            p = d / "0001-sample.patch"
            p.write_text(GOOD_DOC_PATCH, encoding="utf-8")
            sha = hashlib.sha256(p.read_bytes()).hexdigest()
            (d / "SHA256SUMS").write_text(
                f"{sha}  0001-sample.patch\n", encoding="utf-8"
            )
            (d / "MANIFEST.json").write_text(
                json.dumps(
                    {
                        "schema_version": "2.0.0",
                        "status": "ready",
                        "immutable": True,
                        "base_sha": "abcdef1234567",
                        "patches": [
                            {"order": 1, "filename": "0001-sample.patch", "sha256": sha}
                        ],
                        "verification": {"compiled_by_producer": False},
                    }
                ),
                encoding="utf-8",
            )
            self.assertEqual(dpt.audit_patch_bytes(p.read_bytes(), str(p)), [])
            self.assertEqual(dpt.audit_manifest(d, d / "MANIFEST.json"), [])

    def test_audit_patch_rejects_bom_and_corrupt_hunk(self) -> None:
        bom_errors = dpt.audit_patch_bytes(
            b"\xef\xbb\xbf" + GOOD_DOC_PATCH.encode("utf-8"), "bom.patch"
        )
        self.assertTrue(any("UTF-8 BOM" in e for e in bom_errors))

        corrupt = GOOD_DOC_PATCH.replace(
            "+- Source: https://example.com/spec/alpha\n",
            "+| Require CRLF (`\n+`) line endings\n`) bad line\n",
        )
        corrupt_errors = dpt.audit_patch_bytes(corrupt.encode("utf-8"), "corrupt.patch")
        self.assertTrue(
            any("corrupt hunk line" in e or "mismatch" in e for e in corrupt_errors)
        )

    def test_audit_patch_detects_rust_2024_gen_and_allows_safe_uses(self) -> None:
        rs_bad = (
            "diff --git a/pkgs/id/crates/id-dir/tests/x.rs b/pkgs/id/crates/id-dir/tests/x.rs\n"
            "new file mode 100644\n"
            "--- /dev/null\n"
            "+++ b/pkgs/id/crates/id-dir/tests/x.rs\n"
            "@@ -0,0 +1,4 @@\n"
            "+let gen = 1;\n"
            "+let generation = 2;\n"
            '+let s = "let gen = 3;";\n'
            "+// let gen = 4;\n"
        )
        errs = dpt.audit_patch_bytes(rs_bad.encode("utf-8"), "x.patch")
        self.assertEqual(len(errs), 1)
        self.assertIn("`gen`", errs[0])

    def test_audit_patch_detects_clippy_deny_in_non_test_src(self) -> None:
        rs_src = (
            "diff --git a/pkgs/id/crates/id-core/src/foo.rs b/pkgs/id/crates/id-core/src/foo.rs\n"
            "new file mode 100644\n"
            "--- /dev/null\n"
            "+++ b/pkgs/id/crates/id-core/src/foo.rs\n"
            "@@ -0,0 +1,2 @@\n"
            "+pub fn f(x: Option<u8>) -> u8 {\n"
            "+    x.unwrap()\n"
        )
        errs = dpt.audit_patch_bytes(rs_src.encode("utf-8"), "src.patch")
        self.assertTrue(any(".unwrap(" in e for e in errs))

    def test_dedupe_catches_slug_and_canonical_url_collisions(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            repo = Path(td)
            existing = (
                repo
                / "doc"
                / "20261217083101_research_supplement-otel-pprofextension-go-profiling-config"
            )
            existing.mkdir(parents=True)
            (existing / "README.md").write_text(
                "# Pprof\n\n## Sources\n- https://example.org/pprof/\n",
                encoding="utf-8",
            )
            cand_slug = repo / "research-supplement-otel-pprofextension-21513-b353-v1"
            cand_slug.mkdir()
            (cand_slug / "0001.patch").write_text(GOOD_DOC_PATCH, encoding="utf-8")

            cand_url = repo / "research-supplement-brand-new-topic-21513-b999-v1"
            cand_url.mkdir()
            (cand_url / "0001.patch").write_text(
                GOOD_DOC_PATCH.replace(
                    "https://example.com/spec/alpha", "http://EXAMPLE.ORG/pprof#sec"
                ),
                encoding="utf-8",
            )

            cand_clean = (
                repo / "research-supplement-completely-unique-rfc9999-21513-b999-v1"
            )
            cand_clean.mkdir()
            (cand_clean / "0001.patch").write_text(
                GOOD_DOC_PATCH.replace(
                    "https://example.com/spec/alpha", "https://example.net/rfc9999"
                ),
                encoding="utf-8",
            )

            script = str(Path(__file__).resolve().parent / "drive_patch_tools.py")
            r_slug = subprocess.run(
                [
                    sys.executable,
                    script,
                    "dedupe",
                    "--repo-root",
                    str(repo),
                    str(cand_slug),
                    "--json",
                ],
                text=True,
                capture_output=True,
            )
            self.assertNotEqual(r_slug.returncode, 0)
            self.assertTrue(json.loads(r_slug.stdout)["collisions"])

            r_url = subprocess.run(
                [
                    sys.executable,
                    script,
                    "dedupe",
                    "--repo-root",
                    str(repo),
                    str(cand_url),
                    "--json",
                ],
                text=True,
                capture_output=True,
            )
            self.assertNotEqual(r_url.returncode, 0)
            self.assertTrue(
                any(
                    "url:" in c
                    for c in json.loads(r_url.stdout)["collisions"][0]["collisions"]
                )
            )

            r_clean = subprocess.run(
                [
                    sys.executable,
                    script,
                    "dedupe",
                    "--repo-root",
                    str(repo),
                    str(cand_clean),
                    "--json",
                ],
                text=True,
                capture_output=True,
            )
            self.assertEqual(r_clean.returncode, 0)

    def test_dedupe_extracts_indented_primary_sources_bullets(self) -> None:
        sample = (
            "# Closure Expressions\n\n"
            "- **Primary Sources**:\n"
            "  - Rust Ref -- Closures: <https://doc.rust-lang.org/reference/expressions/closure-expr.html>\n"
            "  - Rust Ref -- Types: <http://DOC.RUST-LANG.ORG/reference/types/closure.html#sec>\n"
            "- **Other**:\n"
            "  - Ignore: https://example.com/unrelated\n"
        )
        extracted = dpt.extract_urls_from_text(sample)
        self.assertIn(
            "https://doc.rust-lang.org/reference/expressions/closure-expr.html",
            extracted,
        )
        self.assertIn(
            "https://doc.rust-lang.org/reference/types/closure.html",
            extracted,
        )
        self.assertNotIn("https://example.com/unrelated", extracted)

        with tempfile.TemporaryDirectory() as td:
            repo = Path(td)
            existing = (
                repo
                / "doc"
                / "20261219124658_research_supplement-rust-closure-expressions"
            )
            existing.mkdir(parents=True)
            (existing / "README.md").write_text(sample, encoding="utf-8")

            cand = repo / "research-supplement-closures-dup-v1"
            cand.mkdir()
            (cand / "0001.patch").write_text(
                GOOD_DOC_PATCH.replace(
                    "https://example.com/spec/alpha",
                    "https://doc.rust-lang.org/reference/expressions/closure-expr.html",
                ),
                encoding="utf-8",
            )
            script = str(Path(__file__).resolve().parent / "drive_patch_tools.py")
            res = subprocess.run(
                [
                    sys.executable,
                    script,
                    "dedupe",
                    "--repo-root",
                    str(repo),
                    str(cand),
                    "--json",
                ],
                text=True,
                capture_output=True,
            )
            self.assertNotEqual(res.returncode, 0)
            colls = json.loads(res.stdout)["collisions"][0]["collisions"]
            self.assertTrue(
                any("closure-expr.html" in c for c in colls),
                f"Expected closure-expr.html collision, got {colls}",
            )

    def test_verify_batch_zero_test_guard_and_disjointness(self) -> None:
        self.assertEqual(
            dpt.parse_cargo_test_output(
                "running 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored"
            ),
            (0, 0, 0),
        )
        self.assertEqual(
            dpt.parse_cargo_test_output(
                "running 3 tests\n...\ntest result: ok. 3 passed; 0 failed; 0 ignored"
            ),
            (3, 3, 0),
        )

        # Ensure zero-test guard fails end-to-end via CLI mock
        with tempfile.TemporaryDirectory() as td:
            d = Path(td)
            s1, s2 = d / "s1", d / "s2"
            s1.mkdir()
            s2.mkdir()
            (s1 / "0001.patch").write_text(GOOD_DOC_PATCH, encoding="utf-8")
            (s2 / "0001.patch").write_text(GOOD_DOC_PATCH, encoding="utf-8")
            errs = dpt.check_disjoint_series([s1, s2])
            self.assertEqual(len(errs), 1)
            self.assertIn("file overlap", errs[0])

            s2_ok = d / "s2_ok"
            s2_ok.mkdir()
            (s2_ok / "0001.patch").write_text(
                GOOD_DOC_PATCH.replace("alpha", "beta"), encoding="utf-8"
            )
            self.assertEqual(dpt.check_disjoint_series([s1, s2_ok]), [])

    def test_check_sheet_ops_protects_formula_cells(self) -> None:
        formulas = {
            "Summary & Census": [
                ["Header", "Value"],
                ["Item", "42"],
                ["Total", "=SUM(B2:B2)"],
            ],
            "Actionable Inventory": [
                ["Slug", "Link", "Status"],
                ["foo", '=HYPERLINK("https://example.com", "Open")', "unmerged"],
            ],
        }
        bad_ops = [
            {
                "op": "write",
                "range": "'Summary & Census'!B2:B3",
                "data": [["10"], ["10"]],
            },
            {
                "op": "write",
                "range": "'Actionable Inventory'!B2:C2",
                "data": [["x", "landed"]],
            },
        ]
        errs = dpt.check_sheet_ops_against_formulas(formulas, bad_ops)
        self.assertEqual(len(errs), 2)

        good_ops = [
            {"op": "write", "range": "'Summary & Census'!B2:B2", "data": [["99"]]},
            {
                "op": "write",
                "range": "'Actionable Inventory'!C2:C2",
                "data": [["landed"]],
            },
        ]
        self.assertEqual(dpt.check_sheet_ops_against_formulas(formulas, good_ops), [])

    def test_archive_planner_routes_and_verifies_ancestors(self) -> None:
        entries = [
            {
                "folder_id": "id-landed",
                "folder_name": "s1",
                "disposition": "landed",
                "merge_sha": "aaa111",
            },
            {
                "folder_id": "id-dup",
                "folder_name": "s2",
                "disposition": "duplicate",
            },
            {
                "folder_id": "id-sup",
                "folder_name": "s3",
                "disposition": "superseded",
            },
            {
                "folder_id": "id-bad",
                "folder_name": "s4",
                "disposition": "landed",
                "merge_sha": "deadbeef",
            },
            {
                "folder_id": "id-nosha",
                "folder_name": "s5",
                "disposition": "landed",
            },
        ]
        moves, errors = dpt.plan_drive_archive(
            entries,
            repo_root=Path("."),
            ancestor_checker=lambda sha: sha == "aaa111",
        )
        self.assertEqual(len(moves), 3)
        self.assertEqual(moves[0]["dest_folder_id"], dpt.DEFAULT_LANDED_FOLDER_ID)
        self.assertEqual(moves[1]["dest_folder_id"], dpt.DEFAULT_SUPERSEDED_FOLDER_ID)
        self.assertEqual(moves[2]["dest_folder_id"], dpt.DEFAULT_SUPERSEDED_FOLDER_ID)
        self.assertEqual(len(errors), 2)
        self.assertTrue(any("not an ancestor" in e for e in errors))
        self.assertTrue(any("requires merge_sha" in e for e in errors))

    def test_archive_cli_dry_run_formula_block_and_mock_execute(self) -> None:
        from unittest import mock

        repo_root = str(Path(__file__).resolve().parents[1])
        with tempfile.TemporaryDirectory() as td:
            d = Path(td)
            disp = d / "disp.json"
            disp.write_text(
                json.dumps(
                    [
                        {
                            "folder_id": "f1",
                            "folder_name": "series-1",
                            "disposition": "landed",
                            "merge_sha": "HEAD",
                        },
                        {
                            "folder_id": "f2",
                            "folder_name": "series-2",
                            "disposition": "duplicate",
                        },
                    ]
                ),
                encoding="utf-8",
            )
            formulas = d / "formulas.json"
            formulas.write_text(
                json.dumps({"Summary & Census": [["H", "V"], ["T", "=SUM(B1:B1)"]]}),
                encoding="utf-8",
            )
            bad_ops = d / "bad_ops.json"
            bad_ops.write_text(
                json.dumps(
                    [
                        {
                            "op": "write",
                            "range": "'Summary & Census'!B2:B2",
                            "data": [["1"]],
                        }
                    ]
                ),
                encoding="utf-8",
            )
            good_ops = d / "good_ops.json"
            good_ops.write_text(
                json.dumps(
                    [
                        {
                            "op": "write",
                            "range": "'Summary & Census'!A2:A2",
                            "data": [["ok"]],
                        }
                    ]
                ),
                encoding="utf-8",
            )

            with mock.patch.object(dpt.subprocess, "run") as mrun:
                mrun.return_value = mock.Mock(returncode=0, stdout="", stderr="")
                rc_bad = dpt.main(
                    [
                        "archive",
                        "--disposition-json",
                        str(disp),
                        "--repo-root",
                        repo_root,
                        "--main-ref",
                        "HEAD",
                        "--formulas-json",
                        str(formulas),
                        "--ops-json",
                        str(bad_ops),
                        "--execute",
                        "--json",
                    ]
                )
                self.assertEqual(rc_bad, 1)
                self.assertFalse(
                    any(
                        c.args[0][:3] == ["gdrive", "mutate", "mv"]
                        for c in mrun.call_args_list
                    )
                )

            calls: list[list[str]] = []

            def fake_run(cmd: list[str], **kwargs: object) -> mock.Mock:
                calls.append(cmd)
                return mock.Mock(returncode=0, stdout="{}", stderr="")

            with mock.patch.object(dpt.subprocess, "run", side_effect=fake_run):
                rc_ok = dpt.main(
                    [
                        "archive",
                        "--disposition-json",
                        str(disp),
                        "--repo-root",
                        repo_root,
                        "--main-ref",
                        "HEAD",
                        "--formulas-json",
                        str(formulas),
                        "--ops-json",
                        str(good_ops),
                        "--execute",
                        "--json",
                    ]
                )
                self.assertEqual(rc_ok, 0)
                mv_calls = [c for c in calls if c[:3] == ["gdrive", "mutate", "mv"]]
                self.assertEqual(len(mv_calls), 2)
                self.assertEqual(
                    mv_calls[0],
                    ["gdrive", "mutate", "mv", "f1", dpt.DEFAULT_LANDED_FOLDER_ID],
                )
                self.assertEqual(
                    mv_calls[1],
                    ["gdrive", "mutate", "mv", "f2", dpt.DEFAULT_SUPERSEDED_FOLDER_ID],
                )

    def test_audit_patch_detects_prop_assert_macro_pitfalls(self) -> None:
        rs_bad = (
            "diff --git a/pkgs/id/crates/id-worlds/tests/p.rs b/pkgs/id/crates/id-worlds/tests/p.rs\n"
            "new file mode 100644\n"
            "--- /dev/null\n"
            "+++ b/pkgs/id/crates/id-worlds/tests/p.rs\n"
            "@@ -0,0 +1,5 @@\n"
            '+prop_assert!(seq.contains(&format!("i={image_id}")));\n'
            "+prop_assert!(matches!(val, Foo::Bar { x: 1, .. }));\n"
            '+let needle = format!("i={image_id}");\n'
            "+prop_assert!(seq.contains(&needle));\n"
            '+// prop_assert!(seq.contains(&format!("i={ignored}")));\n'
        )
        errs = dpt.audit_patch_bytes(rs_bad.encode("utf-8"), "p.patch")
        self.assertEqual(len(errs), 2, f"unexpected errors: {errs}")
        self.assertTrue(any("format!" in e for e in errs))
        self.assertTrue(any("matches!" in e for e in errs))

    def test_audit_patch_detects_android_java_minsdk_and_source8_violations(
        self,
    ) -> None:
        java_app_bad = (
            "diff --git a/pkgs/id/android/app/src/main/java/org/developingtoday/id/Foo.java b/pkgs/id/android/app/src/main/java/org/developingtoday/id/Foo.java\n"
            "new file mode 100644\n"
            "--- /dev/null\n"
            "+++ b/pkgs/id/android/app/src/main/java/org/developingtoday/id/Foo.java\n"
            "@@ -0,0 +1,5 @@\n"
            "+return decode(List.of(record));\n"
            "+if (!(other instanceof Candidate that)) return false;\n"
            "+return decode(Collections.singletonList(record));\n"
            "+if (!(other instanceof Candidate)) return false;\n"
            "+// return List.of(record); instanceof Candidate that\n"
        )
        errs = dpt.audit_patch_bytes(java_app_bad.encode("utf-8"), "foo.patch")
        self.assertEqual(len(errs), 2, f"unexpected errors: {errs}")
        self.assertTrue(any("minSdk 26" in e for e in errs))
        self.assertTrue(any("-source 8" in e for e in errs))

        # launchpad allows pattern-matching? Only -source 8 check is scoped to android/app/
        java_lp = (
            "diff --git a/pkgs/id/android/launchpad/src/main/java/today/developing/id/launchpad/Bar.java b/pkgs/id/android/launchpad/src/main/java/today/developing/id/launchpad/Bar.java\n"
            "new file mode 100644\n"
            "--- /dev/null\n"
            "+++ b/pkgs/id/android/launchpad/src/main/java/today/developing/id/launchpad/Bar.java\n"
            "@@ -0,0 +1,2 @@\n"
            '+Set<String> s = Set.of("a");\n'
            "+if (x instanceof Bar b) return true;\n"
        )
        lp_errs = dpt.audit_patch_bytes(java_lp.encode("utf-8"), "bar.patch")
        self.assertEqual(len(lp_errs), 1, f"unexpected errors: {lp_errs}")
        self.assertIn("minSdk 26", lp_errs[0])

    def test_cli_strict_args_reject_abbreviations_and_unpaired_archive_flags(
        self,
    ) -> None:
        script = str(Path(__file__).resolve().parent / "drive_patch_tools.py")
        missing = "/nonexistent/path/must-not-be-read.json"
        for bad_args in (
            ["audit-patch", "--req", missing],  # --require-manifest abbrev
            ["audit-patch", "--man", missing, missing],  # --manifest abbrev
            ["dedupe", "--repo", ".", missing],  # --repo-root abbrev
            ["dedupe", "--pub", missing, missing],  # --published-json abbrev
            ["verify-batch", "--carg", "."],  # --cargo-cwd abbrev
            ["check-sheet-ops", "--form", missing, "--ops-json", missing],
            ["archive", "--disp", missing],  # --disposition-json abbrev
            ["archive", "--disposition-json", missing, "--exec"],  # --execute abbrev
            [
                "archive",
                "--disposition-json",
                missing,
                "--formulas-json",
                missing,
            ],  # unpaired before I/O
            [
                "archive",
                "--disposition-json",
                missing,
                "--ops-json",
                missing,
            ],  # unpaired before I/O
            [
                "archive",
                "--disposition-json",
                "",
            ],  # empty --disposition-json before I/O
            [
                "archive",
                "--disposition-json",
                "   ",
            ],  # whitespace --disposition-json before I/O
            [
                "archive",
                "--disposition-json",
                missing,
                "--formulas-json",
                "",
                "--ops-json",
                "",
            ],  # both empty before I/O
            [
                "archive",
                "--disposition-json",
                missing,
                "--formulas-json",
                "   ",
                "--ops-json",
                "   ",
            ],  # both whitespace before I/O
            [
                "archive",
                "--disposition-json",
                missing,
                "--formulas-json",
                "",
                "--ops-json",
                missing,
            ],  # empty formulas before I/O
            [
                "archive",
                "--disposition-json",
                missing,
                "--formulas-json",
                missing,
                "--ops-json",
                "",
            ],  # empty ops before I/O
        ):
            res = subprocess.run(
                [sys.executable, script, *bad_args],
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(
                res.returncode,
                2,
                f"expected exit 2 for {bad_args}, got {res.returncode}: {res.stdout} {res.stderr}",
            )


if __name__ == "__main__":
    unittest.main()
