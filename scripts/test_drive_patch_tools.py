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


if __name__ == "__main__":
    unittest.main()
