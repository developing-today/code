#!/usr/bin/env python3
"""Tests for the offline preservation fixture verifier.

Oracle: the manifest's declared fixture file set and independently computed
SHA-256 values. A deliberately removed required file must be reported as
missing bytes, never treated as present from its content identifier.
"""

import hashlib
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).with_name("preservation-fixture.py")
SPEC = importlib.util.spec_from_file_location("preservation_fixture", SCRIPT)
if SPEC is None or SPEC.loader is None:
    raise RuntimeError(f"cannot load verifier: {SCRIPT}")
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)
verify_fixture = MODULE.verify_fixture

FIXTURE = Path(__file__).parents[1] / "preservation" / "fixtures" / "offline-recovery-v1"
EXPECTED_BUNDLED_IDS = {
    "synthetic-save",
    "application-source",
    "roc-world-platform-source",
    "id-world-runtime-source",
    "toolchain-pins",
    "rights-notices",
    "fixture-documentation",
}
EXPECTED_IDENTIFIER_IDS = {
    "roc-compiler",
    "rustc-toolchain",
    "zig-host-tool",
    "wasm-opt",
    "wasm-tools",
    "id-host-binary",
    "wasmtime-crate",
}


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def fixture_document(root: Path) -> dict[str, object]:
    saved = b'{"state":"synthetic"}\n'
    (root / "save").mkdir(parents=True)
    (root / "save" / "state.json").write_bytes(saved)
    return {
        "schema": "id-preservation-fixture/v1",
        "fixture_id": "test-fixture",
        "application": {"id": "test-app", "name": "Test app", "version": "1", "entrypoint": "save/state.json"},
        "runtime": {"host_abi": "test-abi", "interpreter": "test-host", "interpreter_version": "1", "availability": "identifier-only", "fallback_instructions": "Use the source-build fallback."},
        "toolchain": {"test-tool": {"version": "1.0"}},
        "components": [
            {
                "id": "synthetic-save",
                "kind": "saved-state",
                "availability": "bundled",
                "required": True,
                "rights": {"license": "CC0-1.0", "evidence": "authored for this test"},
                "files": [
                    {
                        "path": "save/state.json",
                        "size_bytes": len(saved),
                        "sha256": digest(saved),
                    }
                ],
            },
            {
                "id": "host-runtime",
                "kind": "runtime-reference",
                "availability": "identifier-only",
                "locator": "repo-path:pkgs/id/crates/id-worlds/src/sandbox.rs",
                "content_id": "sha256:" + "a" * 64,
                "rights": {"license": "MIT OR Apache-2.0", "evidence": "not redistributed; source licenses retained"},
                "fallback": {"mode": "source-build", "instructions": "Use the checked-in repository source."},
            },
        ],
        "examples": [{"input": "a", "output": "1"}, {"input": "b", "output": "2"}],
        "build_instructions": ["build from the recorded source"],
        "launch_instructions": ["launch the recovered app"],
    }


class PreservationFixtureTest(unittest.TestCase):
    def test_checked_in_fixture_matches_its_independent_file_set(self) -> None:
        report = verify_fixture(FIXTURE)
        self.assertTrue(report["ok"], report["errors"])
        self.assertEqual(set(report["verified_bytes"]), EXPECTED_BUNDLED_IDS)
        self.assertEqual(set(report["identifier_only"]), EXPECTED_IDENTIFIER_IDS)
        manifest = json.loads((FIXTURE / "manifest.json").read_text())
        self.assertEqual(len(manifest["examples"]), 2)
        self.assertEqual(manifest["fixture_id"], "calc-basic-offline-recovery-v1")

    def test_calc_save_exports_when_the_guest_entrypoint_is_missing(self) -> None:
        import shutil
        import tempfile

        fixture = SCRIPT.parent.parent / "preservation" / "fixtures" / "offline-recovery-v1"
        with tempfile.TemporaryDirectory() as staging:
            copy = Path(staging) / "fixture"
            shutil.copytree(fixture, copy)
            manifest = json.loads((copy / "manifest.json").read_bytes())
            (copy / manifest["application"]["entrypoint"]).unlink()

            verify = subprocess.run(
                [sys.executable, "-I", str(SCRIPT), "verify", str(copy)],
                capture_output=True, text=True, timeout=15, check=False,
            )
            self.assertEqual(verify.returncode, 1)
            self.assertIn("application entrypoint is not a verified bundled file", verify.stderr)

            exported = subprocess.run(
                [sys.executable, "-I", str(SCRIPT), "export-calc-save", str(copy)],
                capture_output=True, text=True, timeout=15, check=False,
            )
            self.assertEqual(exported.returncode, 0, exported.stderr)
            self.assertIn("application entrypoint", exported.stderr)
            self.assertEqual(exported.stdout.splitlines(), [
                "Calculator saved state (read-only; no app executed)",
                "Answer: 0.3",
                "Memory: 0.3",
                "Saved steps: 2",
                "Tape:",
                "  0.1 + 0.2 = 0.3",
            ])

            save = copy / "save" / "calc-basic.snapshot.json"
            save.write_bytes(save.read_bytes().replace(b'"0.3"', b'"9.3"', 1))
            altered = subprocess.run(
                [sys.executable, "-I", str(SCRIPT), "export-calc-save", str(copy)],
                capture_output=True, text=True, timeout=15, check=False,
            )
            self.assertEqual(altered.returncode, 1)
            self.assertEqual(altered.stdout, "")
            self.assertIn("pinned SHA-256", altered.stderr)

    def test_missing_required_component_is_not_satisfied_by_identifier(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            document = fixture_document(root)
            (root / "manifest.json").write_text(json.dumps(document))
            (root / "save" / "state.json").unlink()

            report = verify_fixture(root)

        self.assertFalse(report["ok"])
        self.assertEqual(report["verified_bytes"], [])
        self.assertEqual(report["identifier_only"], ["host-runtime"])
        self.assertTrue(
            any("missing required component: synthetic-save" in error for error in report["errors"]),
            report["errors"],
        )

    def test_bundled_digest_mismatch_fails_the_oracle(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            document = fixture_document(root)
            (root / "manifest.json").write_text(json.dumps(document))
            (root / "save" / "state.json").write_bytes(b'{"state":"changed"}\n')

            report = verify_fixture(root)

        self.assertFalse(report["ok"])
        self.assertTrue(any("digest mismatch: synthetic-save" in error for error in report["errors"]), report["errors"])

    def test_string_path_accepted_and_non_path_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            document = fixture_document(root)
            (root / "manifest.json").write_text(json.dumps(document))
            self.assertTrue(verify_fixture(str(root))["ok"])
        report = verify_fixture(123)
        self.assertFalse(report["ok"])
        self.assertIn("fixture path must be a filesystem path", report["errors"])

    def test_duplicate_manifest_keys_fail_closed(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            document = fixture_document(root)
            text = json.dumps(document)
            (root / "manifest.json").write_text(
                '{"schema": "wrong", ' + text[1:]
            )
            report = verify_fixture(root)
        self.assertFalse(report["ok"])
        self.assertTrue(
            any("duplicate manifest key: schema" in error for error in report["errors"]),
            report["errors"],
        )

    def test_oversized_manifest_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            document = fixture_document(root)
            document["padding"] = "x" * (MODULE.MAX_MANIFEST_BYTES + 1)
            (root / "manifest.json").write_text(json.dumps(document))
            report = verify_fixture(root)
        self.assertFalse(report["ok"])
        self.assertTrue(
            any("exceeds" in error for error in report["errors"]), report["errors"]
        )

    def test_empty_and_nul_fixture_paths_fail_closed(self) -> None:
        # Oracle: an empty path must never resolve to the caller's cwd and
        # verify a manifest the caller did not name; a NUL must be reported,
        # not leaked as ValueError from resolve().
        for bad in ("", "a\x00b"):
            report = verify_fixture(bad)
            self.assertFalse(report["ok"])
            self.assertTrue(
                any("non-empty" in error for error in report["errors"]),
                report["errors"],
            )

    def test_fifo_manifest_and_misshapen_fixture_paths_fail_closed(self):
        # Boundary (#23669): a FIFO manifest must be reported, never
        # block on open; surrogate/overlong fixture paths must return
        # an ok=False report, never leak UnicodeEncodeError/OSError.
        for bad in ("bad\ud800", "x" * 300):
            report = verify_fixture(bad)
            self.assertFalse(report["ok"], bad)
        if hasattr(os, "mkfifo"):
            with tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                os.mkfifo(root / "manifest.json")
                report = verify_fixture(root)
                self.assertFalse(report["ok"])
                self.assertTrue(
                    any("not a regular file" in e for e in report["errors"]),
                    report["errors"],
                )


    def test_deeply_nested_manifest_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "manifest.json").write_text("[" * 200_000 + "]" * 200_000)
            report = verify_fixture(root)
        self.assertFalse(report["ok"])
        self.assertTrue(
            any("cannot read manifest" in error for error in report["errors"]),
            report["errors"],
        )

    def test_cli_rejects_unaccounted_arguments_before_reading_fixture(self) -> None:
        result = subprocess.run(
            [sys.executable, "-I", str(SCRIPT), "verify", "/missing", "extra"],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(result.returncode, 2)
        self.assertIn("usage:", result.stderr)
        self.assertNotIn("cannot read manifest", result.stderr)


    def test_entrypoint_fifo_symlink_and_unknown_fields_fail_closed(self):
        # Oracle (#23569): a fixture whose entrypoint is not verified
        # bundled bytes, or that hides content in a FIFO/symlink, or
        # carries unknown fields / non-bool required, must not verify.
        import copy, os
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            document = fixture_document(root)
            (root / "manifest.json").write_text(json.dumps(document))
            self.assertTrue(verify_fixture(root)["ok"])
            os.mkfifo(root / "sneaky.fifo")
            report = verify_fixture(root)
            self.assertFalse(report["ok"])
            self.assertIn("sneaky.fifo", report["unmanifested_files"])
            (root / "sneaky.fifo").unlink()
            for mutate in (
                lambda d: d["application"].update(entrypoint="nope/missing.bin"),
                lambda d: d.update(surprise=1),
                lambda d: d["components"][0].update(required="yes-please"),
                lambda d: d["components"][0]["files"][0].update(surprise=1),
            ):
                bad = copy.deepcopy(document)
                mutate(bad)
                (root / "manifest.json").write_text(json.dumps(bad))
                self.assertFalse(verify_fixture(root)["ok"], bad)
            (root / "manifest.json").write_text(json.dumps(document))
            outside = Path(temp).parent / "outside-manifest.json"
            outside.write_text(json.dumps(document))
            (root / "manifest.json").unlink()
            (root / "manifest.json").symlink_to(outside)
            try:
                report = verify_fixture(root)
                self.assertFalse(report["ok"])
                self.assertTrue(any("outside" in e for e in report["errors"]))
            finally:
                outside.unlink(missing_ok=True)
        self.assertEqual(MODULE.main(["verify", 123]), 2)


    def test_untrusted_values_cannot_forge_or_break_diagnostics(self):
        # Boundary (#23995): newline/surrogate values were interpolated
        # raw into ERROR/VERIFIED lines.
        report = verify_fixture("/nope\nFORGED")
        self.assertFalse(report["ok"])
        self.assertTrue(all("\n" not in e for e in report["errors"]))
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            document = fixture_document(root)
            document["fixture_id"] = "x\nVERIFIED forged"
            document["components"][0]["id"] = "bad\ud800id"
            (root / "manifest.json").write_text(json.dumps(document))
            report = verify_fixture(root)
            for error in report["errors"]:
                self.assertNotIn("\n", error)
                error.encode("utf-8")
            (root / "evil\nname.txt").write_text("x")
            report = verify_fixture(root)
            self.assertTrue(
                any("unmanifested" in e and "\\n" in e for e in report["errors"]),
                report["errors"],
            )

    def test_provenance_fields_are_validated(self):
        # Boundary (#23995): recovery/captured_at/source_commit were
        # allowlisted but never validated.
        import copy
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            document = fixture_document(root)
            good = copy.deepcopy(document)
            good.update(
                captured_at="2026-12-12T04:20:00Z",
                source_commit="5cd9ab0436e821d93b40e2a5ed7421d3b824fec6",
                recovery={"codec": "snapshot JSON", "trace": ["0.1 + 0.2"]},
            )
            (root / "manifest.json").write_text(json.dumps(good))
            self.assertTrue(verify_fixture(root)["ok"], verify_fixture(root))
            for field, value in (
                ("captured_at", 12345), ("captured_at", "yesterday"),
                ("source_commit", "not-a-commit"), ("source_commit", 42),
                ("recovery", "trust me"), ("recovery", {}),
                ("recovery", {"codec": 7}), ("recovery", {"trace": []}),
            ):
                bad = copy.deepcopy(good); bad[field] = value
                (root / "manifest.json").write_text(json.dumps(bad))
                report = verify_fixture(root)
                self.assertFalse(report["ok"], (field, value))
                self.assertTrue(any(field in e for e in report["errors"]), report["errors"])

if __name__ == "__main__":
    unittest.main()
