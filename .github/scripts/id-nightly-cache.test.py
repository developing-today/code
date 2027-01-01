"""Regression tests for the nightly Nix artifact handoff.

Oracles: the cache verdict is independent of heavy test verdicts, and only
a live, nonempty artifact from the requested run and attempt is admissible.
"""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import textwrap
import unittest


WORKFLOW = (
    Path(__file__).resolve().parents[1] / "workflows" / "id-e2e-nightly.yml"
).read_text()
WARMUP, MATRIX = WORKFLOW.split("\n  warmup:\n", 1)[1].split("\n  check:\n", 1)
WARMUP, CRANE = WARMUP.split("\n  crane-deps:\n", 1)


class NightlyCacheTest(unittest.TestCase):
    def test_unmasked_handoff_and_cold_fallback(self):
        self.assertNotIn("continue-on-error:", WARMUP)
        self.assertIn("if-no-files-found: error", WARMUP)
        self.assertIn("nix store verify", WARMUP)
        self.assertIn("!cancelled()", MATRIX.split("runs-on:", 1)[0])
        self.assertIn("needs.warmup.outputs.cargo_ok == 'success'", MATRIX)
        handoff = MATRIX.split("- uses: actions/download-artifact@", 1)[1].split(
            "timeout-minutes:", 1
        )[0]
        self.assertNotIn("continue-on-error:", handoff)
        self.assertIn("needs.warmup.result == 'success'", handoff)
        self.assertIn("needs.warmup.outputs.cache_id", handoff)
        self.assertIn("--max-jobs 0", handoff)
        for step in ("download", "prefill"):
            self.assertIn(f"steps.{step}.outcome == 'failure'", handoff)

    def test_no_per_path_cache_clients(self):
        self.assertNotIn("magic-nix-cache-action@", WORKFLOW)
        self.assertIn("actions/cache/save@", WARMUP)
        self.assertIn("fallback = true", MATRIX)

    def test_crane_pair_only_reuses_dependencies(self):
        self.assertIn(
            "for package in check-cargo-artifacts check-cargo-vendor-dir", CRANE
        )
        self.assertNotIn("id-web-unchecked", CRANE)
        self.assertNotIn("#checks.", CRANE)
        self.assertNotIn("continue-on-error:", CRANE)
        self.assertIn("nix store verify", CRANE)
        self.assertNotIn("lookup-only:", CRANE)
        self.assertIn("actions/cache/restore@", CRANE)
        self.assertIn("actions/cache/save@", CRANE)
        self.assertIn("actions/upload-artifact@", CRANE)
        self.assertIn("if-no-files-found: error", CRANE)
        self.assertIn("name: id-nightly-crane-${{ github.run_attempt }}", CRANE)
        self.assertIn("steps.crane_publish.outputs.artifact-id", CRANE)
        transfer = CRANE.split("- name: Verify both Crane closures", 1)[1].split(
            "- uses: actions/cache/save@", 1
        )[0]
        self.assertNotIn("if:", transfer)
        self.assertLess(
            transfer.index("nix store verify"),
            transfer.index("actions/upload-artifact@"),
        )
        self.assertIn("id-check-cargo-nix-cache-v4-", CRANE)
        self.assertIn("needs: [select-checks, warmup, crane-deps]", MATRIX)
        self.assertIn("needs.crane-deps.result == 'success'", MATRIX)
        self.assertIn("CRANE_KEY: ${{ needs.crane-deps.outputs.key }}", MATRIX)
        self.assertIn(
            "artifact-ids: ${{ needs.crane-deps.outputs.artifact_id }}", MATRIX
        )
        self.assertIn("digest-mismatch: error", MATRIX.split("id: crane_restore", 1)[1])
        self.assertNotIn("actions/cache/restore@", MATRIX)
        for name in ("planted-bug-check", "nixos-integration"):
            self.assertIn(
                f"contains(needs.select-checks.outputs.checks, '{name}')", CRANE
            )
            self.assertIn(f"matrix.check == '{name}'", MATRIX)
        for step in ("crane_restore", "crane_import"):
            self.assertIn(f"steps.{step}.outcome == 'failure'", MATRIX)

    def test_crane_import_rejects_misses_and_unusable_archives(self):
        step = MATRIX.split("- name: Verify shared Crane imports", 1)[1]
        script = textwrap.dedent(step.split("run: |\n", 1)[1].split("\n      # ", 1)[0])
        manifest = b"/nix/store/fixture-artifacts\n/nix/store/fixture-vendor\n"
        key = "id-planted-deps-v1-" + hashlib.sha256(manifest).hexdigest()
        for artifact, roots, info, status, result in (
            ("42", manifest, True, 0, 0),
            ("", manifest, True, 0, 1),
            ("invalid", manifest, True, 0, 1),
            ("42", manifest, False, 0, 1),
            ("42", None, True, 0, 1),
            ("42", b"stale", True, 0, 1),
            ("42", manifest, True, 9, 9),
        ):
            with (
                self.subTest(artifact=artifact, roots=roots, info=info, status=status),
                tempfile.TemporaryDirectory() as tmp,
            ):
                cache = Path(tmp) / "cargo-nix-cache"
                cache.mkdir()
                if info:
                    (cache / "nix-cache-info").write_text("StoreDir: /nix/store\n")
                if roots:
                    (cache / "crane-roots").write_bytes(roots)
                proc = subprocess.run(
                    ["bash", "-c", 'nix() { echo "$*"; return "$STATUS"; }\n' + script],
                    env={
                        "PATH": os.environ["PATH"],
                        "CRANE_ARTIFACT_ID": artifact,
                        "CRANE_KEY": key,
                        "STATUS": str(status),
                        "RUNNER_TEMP": tmp,
                    },
                    capture_output=True,
                    text=True,
                    timeout=5,
                )
                self.assertEqual(proc.returncode, result, proc.stderr + proc.stdout)
                if result != 1:
                    self.assertIn("build --no-link --max-jobs 0", proc.stdout)
                    self.assertIn(
                        f"--substituters file://{cache}?trusted=1", proc.stdout
                    )
                    self.assertIn("check-cargo-artifacts", proc.stdout)
                    self.assertIn("check-cargo-vendor-dir", proc.stdout)
                    self.assertNotIn("#checks.", proc.stdout)
                else:
                    self.assertNotIn("build", proc.stdout)

    def test_crane_prefix_matches_the_active_id_check_key(self):
        producer = (
            Path(__file__).resolve().parents[1] / "workflows" / "id-check.yml"
        ).read_text()
        family = "id-check-cargo-nix-cache-v"
        primary = [
            line.strip().removeprefix("key: ")
            for line in producer.splitlines()
            if line.strip().startswith("key: " + family)
        ]
        consumers = [
            line.strip()
            for line in CRANE.splitlines()
            if line.strip().startswith(family)
        ]
        self.assertEqual(len(primary), 1)
        self.assertEqual(len(consumers), 1)
        prefix = consumers[0]
        self.assertTrue(primary[0].startswith(prefix + "${{ hashFiles("))
        self.assertIn(prefix, [line.strip() for line in producer.splitlines()])
        for path in (
            "pkgs/id/Cargo.lock",
            "pkgs/id/Cargo.toml",
            "pkgs/id/crates/*/Cargo.toml",
            "pkgs/id/examples/*/Cargo.toml",
            "pkgs/id/firmware/Cargo.toml",
            "pkgs/id/.cargo/config.toml",
            "pkgs/id/rust-toolchain.toml",
            "pkgs/id/flake.lock",
            "pkgs/id/flake.nix",
            "pkgs/id/nix-common.nix",
            "pkgs/id/nix/**",
        ):
            self.assertIn(f"'{path}'", prefix)

    def test_watchdog_reports_both_build_and_log_failures(self):
        step = MATRIX.split("- name: Run heavy check ", 1)[1]
        script = textwrap.dedent(step.split("run: |\n", 1)[1].split("\n      - ", 1)[0])
        self.assertIn("steps.heavy.outcome != 'skipped'", step)
        self.assertIn("if-no-files-found: error", step)
        for build, log, expected in ((0, 0, 0), (20, 0, 20), (0, 21, 21)):
            with (
                self.subTest(build=build, log=log),
                tempfile.TemporaryDirectory() as tmp,
            ):
                summary = Path(tmp) / "summary"
                proc = subprocess.run(
                    [
                        "bash",
                        "-c",
                        'nix() { sleep 0.1; echo evidence; return "$BUILD"; }\n'
                        'tee() { cat; return "$LOG"; }\n' + script,
                    ],
                    env={
                        "PATH": os.environ["PATH"],
                        "BUILD": str(build),
                        "LOG": str(log),
                        "CHECK_NAME": "fixture",
                        "RUNNER_TEMP": tmp,
                        "GITHUB_STEP_SUMMARY": str(summary),
                    },
                    cwd=tmp,
                    capture_output=True,
                    text=True,
                    timeout=5,
                )
                self.assertEqual(proc.returncode, expected, proc.stderr + proc.stdout)
                self.assertIn("evidence", proc.stdout)
                self.assertIn("Check fixture elapsed seconds:", summary.read_text())

    def test_publication_receipt(self):
        # Execute the actual workflow check against a local stand-in for gh.
        verifier = WARMUP.split("- name: Verify the published artifact", 1)[1]
        script = textwrap.dedent(
            verifier.split("run: |\n", 1)[1].split("\n      - ", 1)[0]
        )
        fixture = {
            "id": 420,
            "name": "id-nightly-nix-cache-2",
            "workflow_run": {"id": 70},
            "size_in_bytes": 25,
            "expired": False,
        }
        for change in (
            {},
            {"id": 421},
            {"name": "id-nightly-nix-cache-1"},
            {"workflow_run": {"id": 71}},
            {"size_in_bytes": 0},
            {"size_in_bytes": "unknown"},
            {"expired": True},
        ):
            with self.subTest(change=change):
                proc = subprocess.run(
                    ["bash", "-c", 'gh() { echo "$DATA"; }\nsleep() { :; }\n' + script],
                    env={
                        "PATH": os.environ["PATH"],
                        "DATA": json.dumps(fixture | change),
                        "ARTIFACT_ID": "420",
                        "GITHUB_RUN_ID": "70",
                        "GITHUB_RUN_ATTEMPT": "2",
                        "GITHUB_REPOSITORY": "example/repo",
                        "GITHUB_STEP_SUMMARY": os.devnull,
                    },
                    capture_output=True,
                    text=True,
                    timeout=5,
                )
                self.assertEqual(
                    proc.returncode, int(bool(change)), proc.stderr + proc.stdout
                )


if __name__ == "__main__":
    unittest.main()
