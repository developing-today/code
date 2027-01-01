#!/usr/bin/env python3
"""Tests for scripts/nightly-from-main.sh — real git fixtures, no network.

Run:  python3 -m unittest discover -s pkgs/cold-store-reaper/tests -v
  or: python3 pkgs/cold-store-reaper/tests/test_nightly_from_main.py

Oracle: the fixture repository's own refs are the reference model. The
launcher must execute the `nightly-backup.sh` blob that `origin/main`
points at, from a checkout it owns, no matter which branch (or how
dirty) the shared clone is sitting on (code#6581: the scheduled
cold-store-nightly.service read its job script out of the shared
primary checkout, so a long-lived feature branch silently pinned the
scheduled route to a stale script that had lost the
export-d1-gateway step).

Failure stays loud: when `origin/main` cannot be fetched the launcher
must exit non-zero WITHOUT falling back to whatever script happens to
be in the working tree.
"""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "scripts" / "nightly-from-main.sh"

STUB_NIGHTLY = """#!/usr/bin/env bash
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
printf 'nightly marker: %s\\n' "$(cat "$here/version")"
printf 'nightly cold-store-bin: %s\\n' "${COLD_STORE_BIN:-}"
"""


def git(*args, cwd):
    return subprocess.run(
        ["git", *args],
        cwd=cwd,
        check=True,
        capture_output=True,
        text=True,
        env={**os.environ, "GIT_CONFIG_NOSYSTEM": "1", "HOME": str(cwd)},
    )


class TestNightlyFromMain(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        root = Path(self.tmp.name)
        self.tmpdir_path = root

    def tearDown(self):
        self.tmp.cleanup()

    def make_clone(self, name="clone", with_origin=True):
        root = self.tmpdir_path
        clone = root / name
        clone.mkdir()
        git("init", "-q", "-b", "main", cwd=clone)
        git("config", "user.email", "t@example.invalid", cwd=clone)
        git("config", "user.name", "test", cwd=clone)
        self.write_version(clone, "main")
        git("add", "pkgs/cold-store-reaper/scripts/nightly-backup.sh", cwd=clone)
        git("add", "pkgs/cold-store-reaper/scripts/version", cwd=clone)
        git("commit", "-q", "-m", "main version", cwd=clone)
        if with_origin:
            git("remote", "add", "origin", str(clone), cwd=clone)
        return clone

    def write_version(self, repo, value):
        scripts = repo / "pkgs" / "cold-store-reaper" / "scripts"
        scripts.mkdir(parents=True, exist_ok=True)
        nightly = scripts / "nightly-backup.sh"
        nightly.write_text(STUB_NIGHTLY)
        nightly.chmod(0o755)
        (scripts / "version").write_text(value + "\n")

    def commit_version(self, repo, value, message):
        self.write_version(repo, value)
        git("add", "pkgs/cold-store-reaper/scripts", cwd=repo)
        git("commit", "-q", "-m", message, cwd=repo)

    def run_launcher(self, clone=None, run_dir=None, extra_env=None, args=()):
        env = {
            **os.environ,
            "PATH": os.environ["PATH"],
            "GIT_BIN": "git",
            "COLD_STORE_CLONE": str(clone) if clone else "",
            "COLD_STORE_RUN_DIR": str(run_dir) if run_dir else "",
            "HOME": str(self.tmpdir_path),
        }
        env.update(extra_env or {})
        env = {k: v for k, v in env.items() if v != ""}
        return subprocess.run(
            ["bash", str(SCRIPT), *args],
            capture_output=True,
            text=True,
            env=env,
            cwd=self.tmpdir_path,
        )

    def test_runs_main_script_while_clone_sits_on_stale_branch(self):
        clone = self.make_clone()
        git("checkout", "-q", "-b", "stale", cwd=clone)
        self.commit_version(clone, "stale", "stale version")
        run_dir = self.tmpdir_path / "run"
        self.assertEqual(
            (clone / "pkgs/cold-store-reaper/scripts/version").read_text().strip(),
            "stale",
        )

        proc = self.run_launcher(clone=clone, run_dir=run_dir)

        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertIn("nightly marker: main", proc.stdout)
        self.assertNotIn("nightly marker: stale", proc.stdout)
        self.assertEqual(
            (run_dir / "pkgs/cold-store-reaper/scripts/version").read_text().strip(),
            "main",
        )
        main_sha = git("rev-parse", "main", cwd=clone).stdout.strip()
        run_sha = git("rev-parse", "HEAD", cwd=run_dir).stdout.strip()
        self.assertEqual(run_sha, main_sha)

    def test_converges_when_main_moves_forward(self):
        clone = self.make_clone()
        git("checkout", "-q", "-b", "stale", cwd=clone)
        self.commit_version(clone, "stale", "stale version")
        run_dir = self.tmpdir_path / "run"

        first = self.run_launcher(clone=clone, run_dir=run_dir)
        self.assertEqual(first.returncode, 0, first.stderr)
        self.assertIn("nightly marker: main", first.stdout)

        git("checkout", "-q", "main", cwd=clone)
        self.commit_version(clone, "main2", "main moves forward")
        git("checkout", "-q", "stale", cwd=clone)

        second = self.run_launcher(clone=clone, run_dir=run_dir)

        self.assertEqual(second.returncode, 0, second.stderr)
        self.assertIn("nightly marker: main2", second.stdout)
        self.assertEqual(
            (run_dir / "pkgs/cold-store-reaper/scripts/version").read_text().strip(),
            "main2",
        )

    def test_dirty_run_dir_is_reset_to_main(self):
        clone = self.make_clone()
        run_dir = self.tmpdir_path / "run"
        first = self.run_launcher(clone=clone, run_dir=run_dir)
        self.assertEqual(first.returncode, 0, first.stderr)
        tracked = run_dir / "pkgs/cold-store-reaper/scripts/version"
        tracked.write_text("tampered\n")

        second = self.run_launcher(clone=clone, run_dir=run_dir)

        self.assertEqual(second.returncode, 0, second.stderr)
        self.assertEqual(tracked.read_text().strip(), "main")

    def test_fetch_failure_is_loud_and_runs_nothing(self):
        clone = self.make_clone(with_origin=False)
        run_dir = self.tmpdir_path / "run"

        proc = self.run_launcher(clone=clone, run_dir=run_dir)

        self.assertNotEqual(proc.returncode, 0)
        self.assertNotIn("nightly marker:", proc.stdout)
        self.assertIn("origin/main", proc.stderr)
        self.assertFalse(
            run_dir.exists(), "run dir must not be created on fetch failure"
        )

    def test_arguments_are_rejected_before_work(self):
        clone = self.make_clone()
        run_dir = self.tmpdir_path / "run"

        proc = self.run_launcher(clone=clone, run_dir=run_dir, args=("unexpected",))

        self.assertEqual(proc.returncode, 2)
        self.assertIn("unexpected argument", proc.stderr)
        self.assertFalse(run_dir.exists())

    def test_hands_the_clone_binary_to_the_job(self):
        clone = self.make_clone()
        binary = clone / "pkgs/cold-store-reaper/cold-store"
        binary.write_text("#!/usr/bin/env bash\nexit 0\n")
        binary.chmod(0o755)
        run_dir = self.tmpdir_path / "run"

        proc = self.run_launcher(clone=clone, run_dir=run_dir)

        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertIn(f"nightly cold-store-bin: {binary}", proc.stdout)

    def install_reference_fixture(self, clone):
        store = clone / "pkgs/cold-store-reaper"
        binary = store / "cold-store"
        binary.write_text("#!/usr/bin/env bash\nexit 0\n")
        binary.chmod(0o755)
        (store / "cold_store.py").write_text("# cold_store_ref_v\n")
        (store / "scripts/export-turso.sh").write_text(
            "# TURSO_BACKUP_REUSE_UNCHANGED\n"
        )
        git("add", "pkgs/cold-store-reaper", cwd=clone)
        git("commit", "-q", "-m", "reference-compatible fixture", cwd=clone)

    def test_reference_mode_uses_only_refreshed_tracked_writer(self):
        clone = self.make_clone()
        self.install_reference_fixture(clone)
        run_dir = self.tmpdir_path / "run"
        proc = self.run_launcher(
            clone=clone,
            run_dir=run_dir,
            extra_env={"TURSO_BACKUP_REUSE_UNCHANGED": "1"},
        )
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertIn(
            f"nightly cold-store-bin: {run_dir}/pkgs/cold-store-reaper/cold-store",
            proc.stdout,
        )

    def test_reference_mode_refuses_external_writer(self):
        clone = self.make_clone()
        self.install_reference_fixture(clone)
        run_dir = self.tmpdir_path / "run"
        proc = self.run_launcher(
            clone=clone,
            run_dir=run_dir,
            extra_env={
                "TURSO_BACKUP_REUSE_UNCHANGED": "1",
                "COLD_STORE_BIN": str(clone / "pkgs/cold-store-reaper/cold-store"),
            },
        )
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("requires the refreshed checkout", proc.stderr)
        self.assertNotIn("nightly marker:", proc.stdout)

    def test_reference_mode_refuses_legacy_main_even_with_external_fallback(self):
        clone = self.make_clone()
        binary = clone / "pkgs/cold-store-reaper/cold-store"
        binary.write_text("#!/usr/bin/env bash\nexit 0\n")
        binary.chmod(0o755)
        proc = self.run_launcher(
            clone=clone,
            run_dir=self.tmpdir_path / "run",
            extra_env={"TURSO_BACKUP_REUSE_UNCHANGED": "1"},
        )
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("tracked compatible writer", proc.stderr)
        self.assertNotIn("nightly marker:", proc.stdout)

    def test_explicit_cold_store_bin_wins(self):
        clone = self.make_clone()
        explicit = self.tmpdir_path / "explicit-cold-store"
        explicit.write_text("#!/usr/bin/env bash\nexit 0\n")
        explicit.chmod(0o755)
        run_dir = self.tmpdir_path / "run"

        proc = self.run_launcher(
            clone=clone,
            run_dir=run_dir,
            extra_env={"COLD_STORE_BIN": str(explicit)},
        )

        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertIn(f"nightly cold-store-bin: {explicit}", proc.stdout)


if __name__ == "__main__":
    unittest.main()
