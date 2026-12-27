#!/usr/bin/env python3
"""Live rehost clone verification contract.

Oracle: each live clone must have the same HEAD symref, HEAD oid, and heads/tags
with peeled tag targets as its reconstructed source mirror; any mismatch makes
the four-repository check fail while later repositories are still attempted.

Run: python3 -I infra/github-backup/tests/test_verify_rehost_clones.py
"""

import os
import pathlib
import sys
import tempfile
import unittest
from unittest.mock import patch

BIN = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "bin"))
sys.path.insert(0, BIN)

import verify_rehost_clones


def refs(head):
    return (
        "refs/heads/main",
        head,
        [{"name": "refs/heads/main", "oid": head, "peeled": None}],
    )


class VerifyRehostClonesTests(unittest.TestCase):
    def test_all_live_clones_match_source_heads_and_full_ref_sets(self):
        repos = verify_rehost_clones.FLEET_REPOS
        expected = [refs(f"{index:040x}") for index in range(1, len(repos) + 1)]
        collect = [value for pair in zip(expected, expected) for value in pair]
        clones = []

        def clone(args):
            clones.append(args)

        with tempfile.TemporaryDirectory() as root:
            with (
                patch.object(verify_rehost_clones, "valid_mirror", return_value=True),
                patch.object(
                    verify_rehost_clones.rehost_publish,
                    "collect_refs",
                    side_effect=collect,
                ),
                patch.object(verify_rehost_clones, "_run_git", side_effect=clone),
            ):
                self.assertEqual(verify_rehost_clones.run_all(root), 0)

        self.assertEqual(len(clones), len(repos))
        self.assertEqual(
            [args[2] for args in clones],
            [f"{verify_rehost_clones.BASE_URL}/{repo}" for repo in repos],
        )
        self.assertTrue(all(args[:2] == ["clone", "--bare"] for args in clones))

    def test_ref_mismatch_fails_but_later_endpoints_are_still_cloned(self):
        repos = verify_rehost_clones.FLEET_REPOS
        expected = [refs(f"{index:040x}") for index in range(1, len(repos) + 1)]
        mismatch = refs("f" * 40)
        collect = [expected[0], mismatch]
        for item in expected[1:]:
            collect.extend((item, item))
        clones = []

        with tempfile.TemporaryDirectory() as root:
            with (
                patch.object(verify_rehost_clones, "valid_mirror", return_value=True),
                patch.object(
                    verify_rehost_clones.rehost_publish,
                    "collect_refs",
                    side_effect=collect,
                ),
                patch.object(
                    verify_rehost_clones,
                    "_run_git",
                    side_effect=lambda args: clones.append(args),
                ),
            ):
                self.assertEqual(verify_rehost_clones.run_all(root), 1)

        self.assertEqual(len(clones), len(repos))

    def test_run_git_disables_automatic_background_housekeeping(self):
        # Oracle: the exact argv handed to the subprocess — every git command
        # must carry the -c flags that keep clone/fetch from detaching
        # auto-maintenance/gc writers into the throwaway clone (#32430).
        captured = {}

        def fake_run(argv, **kwargs):
            captured["argv"] = argv
            return unittest.mock.Mock(returncode=0, stdout="", stderr="")

        with patch.object(verify_rehost_clones.subprocess, "run", fake_run):
            verify_rehost_clones._run_git(["clone", "--bare", "URL", "PATH"])
        self.assertEqual(
            captured["argv"],
            [
                "git",
                "-c",
                "gc.auto=0",
                "-c",
                "maintenance.auto=false",
                "-c",
                "maintenance.autoDetach=false",
                "clone",
                "--bare",
                "URL",
                "PATH",
            ],
        )

    def test_remove_tree_retries_transient_enotempty(self):
        # Oracle: a tree whose first removal attempt fails with ENOTEMPTY is
        # gone afterwards and _remove_tree reports success (#32430).
        real_rmtree = verify_rehost_clones.shutil.rmtree
        attempts = []

        def flaky_rmtree(path, **kwargs):
            attempts.append(path)
            if len(attempts) == 1:
                raise OSError(39, "Directory not empty")
            return real_rmtree(path, **kwargs)

        with tempfile.TemporaryDirectory() as parent:
            tree = os.path.join(parent, "tree")
            os.makedirs(os.path.join(tree, "repo.git"))
            with open(os.path.join(tree, "repo.git", "gc.log"), "w") as fh:
                fh.write("x")
            with (
                patch.object(verify_rehost_clones.shutil, "rmtree", flaky_rmtree),
                patch.object(verify_rehost_clones.time, "sleep", lambda s: None),
            ):
                self.assertTrue(verify_rehost_clones._remove_tree(tree))
            self.assertFalse(os.path.exists(tree))
        self.assertEqual(len(attempts), 2)

    def test_remove_tree_never_raises_when_tree_resists(self):
        # Oracle: after CLEANUP_ATTEMPTS failed removals _remove_tree gives up
        # quietly (returns False) instead of failing the verification (#32430).
        attempts = []

        def stuck_rmtree(path, **kwargs):
            attempts.append(path)
            raise OSError(39, "Directory not empty")

        with (
            patch.object(verify_rehost_clones.shutil, "rmtree", stuck_rmtree),
            patch.object(verify_rehost_clones.time, "sleep", lambda s: None),
        ):
            self.assertFalse(verify_rehost_clones._remove_tree("/nonexistent/x"))
        self.assertEqual(len(attempts), verify_rehost_clones.CLEANUP_ATTEMPTS)

    def test_verify_run_survives_cleanup_enotempty(self):
        # Oracle: run_all still returns 0 when the first tempdir removal hits
        # ENOTEMPTY — cleanup of a throwaway clone must not fail a completed
        # verification (#32430).
        repos = verify_rehost_clones.FLEET_REPOS
        expected = [refs(f"{index:040x}") for index in range(1, len(repos) + 1)]
        collect = [value for pair in zip(expected, expected) for value in pair]
        real_rmtree = verify_rehost_clones.shutil.rmtree
        state = {"failed_once": False}

        def flaky_rmtree(path, **kwargs):
            if not state["failed_once"]:
                state["failed_once"] = True
                raise OSError(39, "Directory not empty")
            return real_rmtree(path, **kwargs)

        with tempfile.TemporaryDirectory() as root:
            with (
                patch.object(verify_rehost_clones, "valid_mirror", return_value=True),
                patch.object(
                    verify_rehost_clones.rehost_publish,
                    "collect_refs",
                    side_effect=collect,
                ),
                patch.object(
                    verify_rehost_clones, "_run_git", side_effect=lambda a: None
                ),
                patch.object(verify_rehost_clones.shutil, "rmtree", flaky_rmtree),
                patch.object(verify_rehost_clones.time, "sleep", lambda s: None),
            ):
                self.assertEqual(verify_rehost_clones.run_all(root), 0)
        self.assertTrue(state["failed_once"])

    def test_unknown_argument_fails_before_tempdir_or_git(self):
        with tempfile.TemporaryDirectory() as parent:
            root = os.path.join(parent, "not-created")
            with patch.object(verify_rehost_clones, "_run_git") as git:
                self.assertEqual(
                    verify_rehost_clones.main(["--root", root, "--unexpected"]), 2
                )
            self.assertFalse(os.path.exists(root))
            git.assert_not_called()


if __name__ == "__main__":
    unittest.main()
