#!/usr/bin/env python3
"""Plain mirror sync oracle: destination refs equal the source after a run."""

import io
import os
import random
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "bin"))
import plain_mirror


def git(*args):
    return subprocess.run(
        ["git", *args], check=True, capture_output=True, text=True
    ).stdout.strip()


def ref_map(output):
    return {
        fields[1]: fields[0]
        for line in output.splitlines()
        if len(fields := line.split()) == 2
    }


class PlainMirrorTests(unittest.TestCase):
    def test_sync_mirror_makes_destination_refs_equal_source(self):
        with tempfile.TemporaryDirectory() as root:
            source = os.path.join(root, "source.git")
            destination = os.path.join(root, "destination.git")
            work = os.path.join(root, "work")
            git("init", "-b", "main", "--bare", source)
            git("init", "-b", "main", "--bare", destination)
            git("init", "-b", "main", work)
            git("-C", work, "config", "user.name", "Test")
            git("-C", work, "config", "user.email", "test@example.invalid")
            with open(os.path.join(work, "README.md"), "w", encoding="utf-8") as f:
                f.write("mirror test\n")
            git("-C", work, "add", "README.md")
            git("-C", work, "commit", "-m", "initial")
            git("-C", work, "branch", "-M", "main")
            git("-C", work, "tag", "v1")
            git("-C", work, "remote", "add", "origin", source)
            git("-C", work, "push", "--all", "origin")
            git("-C", work, "push", "--tags", "origin")
            git("clone", "--mirror", source, os.path.join(root, "local.git"))
            source_path = os.path.join(root, "local.git")
            head = git("--git-dir", source_path, "rev-parse", "refs/heads/main")
            git("--git-dir", source_path, "update-ref", "refs/heads/stale", head)
            git("--git-dir", source_path, "update-ref", "refs/tags/stale-tag", head)

            result = plain_mirror.sync_mirror(source_path, destination)

            source_refs = ref_map(
                git(
                    "--git-dir",
                    source_path,
                    "for-each-ref",
                    "--format=%(objectname) %(refname)",
                    "refs/heads",
                    "refs/tags",
                )
            )
            destination_refs = ref_map(git("ls-remote", "--refs", destination))
            self.assertEqual(destination_refs, source_refs)
            self.assertEqual(result["status"], "verified")

            git("--git-dir", source_path, "update-ref", "-d", "refs/heads/stale")
            git("--git-dir", source_path, "update-ref", "-d", "refs/tags/stale-tag")
            plain_mirror.sync_mirror(source_path, destination)

            source_refs = ref_map(
                git(
                    "--git-dir",
                    source_path,
                    "for-each-ref",
                    "--format=%(objectname) %(refname)",
                    "refs/heads",
                    "refs/tags",
                )
            )
            destination_refs = ref_map(git("ls-remote", "--refs", destination))
            self.assertEqual(destination_refs, source_refs)
            self.assertNotIn("refs/heads/stale", destination_refs)
            self.assertNotIn("refs/tags/stale-tag", destination_refs)

    def test_generated_ref_mutations_preserve_exact_ref_set_invariant(self):
        # A fixed seed makes failures reproducible while generating varied
        # source/destination sets and create/update/delete sequences.
        rng = random.Random(0x8584)
        with tempfile.TemporaryDirectory() as root:
            source = os.path.join(root, "source.git")
            destination = os.path.join(root, "destination.git")
            work = os.path.join(root, "work")
            git("init", "-b", "main", "--bare", source)
            git("init", "-b", "main", "--bare", destination)
            git("init", "-b", "main", work)
            git("-C", work, "config", "user.name", "Test")
            git("-C", work, "config", "user.email", "test@example.invalid")
            commits = []
            for index in range(5):
                with open(os.path.join(work, "README.md"), "w", encoding="utf-8") as f:
                    f.write(f"generated mirror commit {index}\n")
                git("-C", work, "add", "README.md")
                git("-C", work, "commit", "-m", f"generated {index}")
                commits.append(git("-C", work, "rev-parse", "HEAD"))

            git("-C", work, "remote", "add", "source", source)
            git("-C", work, "remote", "add", "destination", destination)
            for index, oid in enumerate(commits):
                git("-C", work, "update-ref", f"refs/heads/seed-{index}", oid)
            git("-C", work, "push", "--all", "source")
            git("-C", work, "push", "--all", "destination")
            for index in range(len(commits)):
                git("--git-dir", source, "update-ref", "-d", f"refs/heads/seed-{index}")
                git(
                    "--git-dir",
                    destination,
                    "update-ref",
                    "-d",
                    f"refs/heads/seed-{index}",
                )

            source_refs = {"refs/heads/main": commits[0], "refs/tags/v0": commits[0]}
            destination_refs = {
                "refs/heads/obsolete": commits[1],
                "refs/tags/old": commits[2],
            }
            for ref, oid in source_refs.items():
                git("--git-dir", source, "update-ref", ref, oid)
            for ref, oid in destination_refs.items():
                git("--git-dir", destination, "update-ref", ref, oid)
            git("--git-dir", source, "symbolic-ref", "HEAD", "refs/heads/main")

            ref_names = [
                f"refs/{kind}/generated-{index}"
                for kind in ("heads", "tags")
                for index in range(6)
            ]
            operations = []
            for _ in range(60):
                ref = rng.choice(ref_names)
                operation = rng.choice(("create", "update", "delete"))
                oid = rng.choice(commits)
                operations.append((operation, ref, oid))

            # The first pass must erase arbitrary destination-only refs.
            plain_mirror.sync_mirror(source, destination)
            self.assertEqual(
                ref_map(
                    git(
                        "--git-dir",
                        destination,
                        "for-each-ref",
                        "--format=%(objectname) %(refname)",
                        "refs/heads",
                        "refs/tags",
                    )
                ),
                source_refs,
            )
            for operation, ref, oid in operations:
                exists = ref in source_refs
                if operation == "delete":
                    if exists:
                        git("--git-dir", source, "update-ref", "-d", ref)
                        del source_refs[ref]
                elif operation == "create" and not exists:
                    git("--git-dir", source, "update-ref", ref, oid)
                    source_refs[ref] = oid
                elif operation == "update" and exists:
                    git("--git-dir", source, "update-ref", ref, oid)
                    source_refs[ref] = oid

                plain_mirror.sync_mirror(source, destination)
                actual_refs = ref_map(
                    git(
                        "--git-dir",
                        destination,
                        "for-each-ref",
                        "--format=%(objectname) %(refname)",
                        "refs/heads",
                        "refs/tags",
                    )
                )
                self.assertEqual(actual_refs, source_refs, (operation, ref, oid))

    def test_default_branch_is_replaced_before_pruning_old_default(self):
        calls = mock.Mock()
        with (
            mock.patch.object(plain_mirror, "valid_mirror", return_value=True),
            mock.patch.object(
                plain_mirror,
                "_refs",
                side_effect=[{"refs/heads/new": "oid"}, {"refs/heads/new": "oid"}],
            ) as refs,
            mock.patch.object(
                plain_mirror,
                "_gh",
                side_effect=["false", "old", ""],
            ) as gh,
            mock.patch.object(
                plain_mirror,
                "_git",
                side_effect=["refs/heads/new", "", ""],
            ) as git_call,
        ):
            calls.attach_mock(refs, "refs")
            calls.attach_mock(gh, "gh")
            calls.attach_mock(git_call, "git")
            result = plain_mirror.sync_mirror(
                "/source.git", "https://github.com/developing-today/code-mirror.git"
            )

        self.assertEqual(result, {"status": "verified", "refs": 1})
        self.assertEqual(
            calls.mock_calls,
            [
                mock.call.refs("/source.git"),
                mock.call.gh(
                    [
                        "repos/developing-today/code-mirror/actions/permissions",
                        "--jq",
                        ".enabled",
                    ]
                ),
                mock.call.gh(
                    ["repos/developing-today/code-mirror", "--jq", ".default_branch"]
                ),
                mock.call.git(["--git-dir", "/source.git", "symbolic-ref", "HEAD"]),
                mock.call.git(
                    [
                        "--git-dir",
                        "/source.git",
                        "push",
                        "https://github.com/developing-today/code-mirror.git",
                        "+refs/heads/*:refs/heads/*",
                        "+refs/tags/*:refs/tags/*",
                    ]
                ),
                mock.call.gh(
                    [
                        "repos/developing-today/code-mirror",
                        "--method",
                        "PATCH",
                        "-f",
                        "default_branch=new",
                    ]
                ),
                mock.call.git(
                    [
                        "--git-dir",
                        "/source.git",
                        "push",
                        "--prune",
                        "https://github.com/developing-today/code-mirror.git",
                        "+refs/heads/*:refs/heads/*",
                        "+refs/tags/*:refs/tags/*",
                    ]
                ),
                mock.call.refs(
                    "https://github.com/developing-today/code-mirror.git", remote=True
                ),
            ],
        )

    def test_ensure_actions_disabled_noops_when_already_disabled(self):
        # #18167 oracle: enabled=false reads back once, no PUT is sent.
        with mock.patch.object(plain_mirror, "_gh", side_effect=["false"]) as gh:
            self.assertFalse(
                plain_mirror.ensure_actions_disabled("developing-today/code-mirror")
            )
        gh.assert_called_once_with(
            [
                "repos/developing-today/code-mirror/actions/permissions",
                "--jq",
                ".enabled",
            ]
        )

    def test_ensure_actions_disabled_redisable_and_readback(self):
        # #18167 oracle: enabled=true triggers one PUT enabled=false
        # and a read-back that must report false.
        with mock.patch.object(
            plain_mirror, "_gh", side_effect=["true", "", "false"]
        ) as gh:
            self.assertTrue(
                plain_mirror.ensure_actions_disabled("developing-today/code-mirror")
            )
        self.assertEqual(
            gh.call_args_list,
            [
                mock.call(
                    [
                        "repos/developing-today/code-mirror/actions/permissions",
                        "--jq",
                        ".enabled",
                    ]
                ),
                mock.call(
                    [
                        "repos/developing-today/code-mirror/actions/permissions",
                        "--method",
                        "PUT",
                        "-F",
                        "enabled=false",
                    ]
                ),
                mock.call(
                    [
                        "repos/developing-today/code-mirror/actions/permissions",
                        "--jq",
                        ".enabled",
                    ]
                ),
            ],
        )

    def test_ensure_actions_disabled_fails_when_still_enabled(self):
        # #18167 oracle: a mirror that still reads enabled after the
        # re-disable attempt fails loudly instead of publishing.
        with mock.patch.object(plain_mirror, "_gh", side_effect=["true", "", "true"]):
            with self.assertRaisesRegex(
                RuntimeError, "still has GitHub Actions enabled"
            ):
                plain_mirror.ensure_actions_disabled("developing-today/code-mirror")

    def test_ensure_actions_disabled_rejects_unexpected_answer(self):
        with mock.patch.object(plain_mirror, "_gh", side_effect=["maybe"]):
            with self.assertRaisesRegex(RuntimeError, "unexpected Actions permissions"):
                plain_mirror.ensure_actions_disabled("developing-today/code-mirror")

    def test_ensure_actions_disabled_uses_guard_token_when_provided(self):
        # #15539 oracle: with GH_GUARD_TOKEN set, guard calls authenticate
        # as the guard token (GH_TOKEN swapped for the call, then restored)
        # because the publish token is not granted the guard permissions.
        seen_tokens = []

        def fake_gh(args):
            seen_tokens.append(os.environ.get("GH_TOKEN"))
            return "false"

        with (
            mock.patch.dict(
                os.environ,
                {"GH_TOKEN": "publish-token", "GH_GUARD_TOKEN": "guard-token"},
            ),
            mock.patch.object(plain_mirror, "_gh", side_effect=fake_gh),
        ):
            self.assertFalse(
                plain_mirror.ensure_actions_disabled("developing-today/code-mirror")
            )
            self.assertEqual(os.environ["GH_TOKEN"], "publish-token")
        self.assertEqual(seen_tokens, ["guard-token"])

    def test_ensure_actions_disabled_skips_loudly_when_guard_token_empty(self):
        # #15539 oracle: GH_GUARD_TOKEN set but empty means the hosted
        # guard-token step failed (installation does not grant the guard
        # permissions); the guard is skipped with a warning and no gh call
        # is attempted, so the publish is not held hostage.
        with (
            mock.patch.dict(os.environ, {"GH_GUARD_TOKEN": ""}),
            mock.patch.object(plain_mirror, "_gh") as gh,
            mock.patch("sys.stderr", new_callable=io.StringIO) as stderr,
        ):
            self.assertFalse(
                plain_mirror.ensure_actions_disabled("developing-today/code-mirror")
            )
        gh.assert_not_called()
        self.assertIn("skipping the Actions-policy guard", stderr.getvalue())

    def test_push_retries_transient_bulk_failure(self):
        # #25769 oracle: a bulk push answered with GitHub's remote
        # Internal Server Error is retried, not failed outright.
        with (
            mock.patch.object(
                plain_mirror,
                "_git",
                side_effect=[
                    RuntimeError("git push failed: remote: Internal Server Error"),
                    "",
                ],
            ) as git_call,
            mock.patch.object(plain_mirror.time, "sleep") as sleep,
        ):
            plain_mirror._push(
                "/source.git",
                "https://github.com/developing-today/code-mirror.git",
                {"refs/heads/main": "oid"},
            )
        self.assertEqual(git_call.call_count, 2)
        sleep.assert_called_once()

    def test_push_isolates_a_poison_ref(self):
        # #25769 oracle: when the bulk push keeps failing transiently,
        # refs are pushed one by one — the refs GitHub accepts land,
        # and the failure names only the ref it rejects.
        def fake_git(args):
            refspec = args[-1]
            if "*" in refspec:
                raise RuntimeError(
                    "git push failed: remote: Internal Server Error "
                    "! [remote rejected] refs/heads/poison (Internal Server Error)"
                )
            if "poison" in refspec:
                raise RuntimeError(
                    "git push failed: remote: Internal Server Error "
                    "! [remote rejected] refs/heads/poison (Internal Server Error)"
                )
            return ""

        with (
            mock.patch.object(plain_mirror, "_git", side_effect=fake_git),
            mock.patch.object(plain_mirror, "_refs", return_value={}),
            mock.patch.object(plain_mirror.time, "sleep"),
        ):
            with self.assertRaisesRegex(
                RuntimeError, r"failed for 1 ref\(s\).*refs/heads/poison"
            ):
                plain_mirror._push(
                    "/source.git",
                    "https://github.com/developing-today/code-mirror.git",
                    {"refs/heads/main": "a", "refs/heads/poison": "b"},
                )

    def test_push_per_ref_recovery_succeeds_when_every_ref_lands(self):
        # #25769 oracle: per-ref isolation that lands every ref is a
        # successful push (the caller's ref verification still runs).
        def fake_git(args):
            if "*" in args[-1]:
                raise RuntimeError("git push failed: remote: Internal Server Error")
            return ""

        with (
            mock.patch.object(plain_mirror, "_git", side_effect=fake_git),
            mock.patch.object(plain_mirror, "_refs", return_value={}),
            mock.patch.object(plain_mirror.time, "sleep"),
        ):
            plain_mirror._push(
                "/source.git",
                "https://github.com/developing-today/code-mirror.git",
                {"refs/heads/main": "a"},
                prune=True,
            )

    def test_push_does_not_retry_non_transient_failure(self):
        with (
            mock.patch.object(
                plain_mirror,
                "_git",
                side_effect=RuntimeError("git push failed: permission denied"),
            ) as git_call,
            mock.patch.object(plain_mirror.time, "sleep") as sleep,
        ):
            with self.assertRaisesRegex(RuntimeError, "permission denied"):
                plain_mirror._push(
                    "/source.git",
                    "https://github.com/developing-today/code-mirror.git",
                    {"refs/heads/main": "oid"},
                )
        self.assertEqual(git_call.call_count, 1)
        sleep.assert_not_called()

    def test_rejects_non_bare_source_before_push(self):
        with tempfile.TemporaryDirectory() as root:
            destination = os.path.join(root, "destination.git")
            git("init", "-b", "main", "--bare", destination)
            with self.assertRaisesRegex(ValueError, "not a valid mirror"):
                plain_mirror.sync_mirror(root, destination)

    def test_cli_rejects_abbreviated_options_before_loading_plan(self):
        # Oracle (#3352): abbreviated CLI options exit 2 before reading backup plan.
        with mock.patch.object(plain_mirror, "backup_root") as backup_root:
            with self.assertRaises(SystemExit):
                plain_mirror.main(["--rep", "developing-today/code"])
            backup_root.assert_not_called()

    def test_push_treats_http_500_and_rpc_failed_as_transient_and_falls_back(self):
        # Oracle (run 52963104836): HTTP 500 / error: 500 / RPC failed on a >2 GB
        # bulk push are transient and recover via _push_ref_by_ref instead of raising.
        for err_msg in (
            "git push failed: error: RPC failed; HTTP 500 curl 22 The requested URL returned error: 500",
            "git push failed: error: 500 Internal error",
            "git push failed: error: RPC failed; curl 55 Send failure",
        ):
            with self.subTest(err_msg=err_msg):
                pushed_calls = []

                def fake_git(args):
                    pushed_calls.append(args)
                    if any("*" in a for a in args):
                        raise RuntimeError(err_msg)
                    return ""

                with (
                    mock.patch.object(plain_mirror, "_git", side_effect=fake_git),
                    mock.patch.object(plain_mirror, "_refs", return_value={}),
                    mock.patch.object(plain_mirror.time, "sleep"),
                ):
                    plain_mirror._push(
                        "/source.git",
                        "https://github.com/developing-today/code-mirror.git",
                        {"refs/heads/main": "a", "refs/heads/feat": "b"},
                    )
                non_bulk = [c for c in pushed_calls if not any("*" in a for a in c)]
                self.assertGreaterEqual(len(non_bulk), 1)
                self.assertEqual(non_bulk[0][-1], "+refs/heads/main:refs/heads/main")

    def test_push_ref_by_ref_pushes_main_first_then_batches_and_bisects_poison(self):
        # Oracle: _push_ref_by_ref pushes default branch (refs/heads/main) FIRST
        # so shared history lands in one push, then pushes remaining refs in
        # bounded batches and recursively bisects a failing batch down to the
        # single poison ref while landing every healthy ref.
        expected = {"refs/heads/main": "0" * 40}
        for i in range(1, 10):
            expected[f"refs/heads/b-{i:02d}"] = f"{i:040x}"
        expected["refs/heads/b-06"] = "6" * 40

        seen_batches = []
        landed = set()

        def fake_git(args):
            refspecs = [a for a in args if a.startswith("+")]
            seen_batches.append(refspecs)
            if any("b-06" in r for r in refspecs):
                raise RuntimeError("git push failed: error: RPC failed; HTTP 500")
            for r in refspecs:
                landed.add(r.split(":", 1)[1])
            return ""

        with (
            mock.patch.object(plain_mirror, "_git", side_effect=fake_git),
            mock.patch.object(plain_mirror, "_refs", return_value={}),
        ):
            failed = plain_mirror._push_ref_by_ref(
                "/nonexistent.git",
                "https://github.com/developing-today/code-mirror.git",
                expected,
                batch_size=4,
            )

        self.assertEqual(seen_batches[0], ["+refs/heads/main:refs/heads/main"])
        # Batch 1 (b-01..b-04) lands in one batch of 4!
        self.assertEqual(len(seen_batches[1]), 4)
        self.assertEqual(failed, ["refs/heads/b-06"])
        expected_landed = set(expected.keys()) - {"refs/heads/b-06"}
        self.assertEqual(landed, expected_landed)

    def test_partitioned_salvage_resumes_without_forcing_or_extra_refs(self):
        # Oracle: a real Git mirror interrupted after one partition group
        # stays red, then converges exactly without a staging branch.
        with tempfile.TemporaryDirectory() as root:
            work = os.path.join(root, "work")
            source = os.path.join(root, "source.git")
            remote = os.path.join(root, "remote.git")
            archive = "salvage/archive/test/oversized"
            ref = "refs/heads/" + archive
            git("init", "-b", "main", work)
            git("-C", work, "config", "user.name", "Test")
            git("-C", work, "config", "user.email", "test@example.invalid")
            git("-C", work, "commit", "--allow-empty", "-m", "main")
            git("clone", "--bare", work, remote)
            git("-C", work, "switch", "-c", archive)
            partitions = []
            for i in range(1, 6):
                # Two complete consecutive archives, like #35496's 101 + 1.
                if i < 5:
                    subject = f"salvage partition {i}/4 of " + "a" * 40
                else:
                    subject = "salvage partition 1/1 of " + "b" * 40
                git("-C", work, "commit", "--allow-empty", "-m", subject)
                partitions.append(git("-C", work, "rev-parse", "HEAD"))
            git("-C", work, "switch", "main")
            git("clone", "--mirror", work, source)
            real_push = plain_mirror._push_once
            sent = []

            def bounded_push(src, dst, specs, *, prune=False):
                # Simulate both the bulk and the isolated push exceeding
                # an HTTP transfer limit. Only unforced chunks can pass.
                if any(item.startswith("+") for item in specs):
                    raise RuntimeError("RPC failed; HTTP 500")
                self.assertFalse(prune)
                self.assertEqual(len(specs), 1)
                oid, target = specs[0].split(":")
                self.assertEqual(target, ref)
                sent.append(oid)
                if len(sent) == 2:
                    raise RuntimeError("interrupted")
                real_push(src, dst, specs)

            with (
                mock.patch.object(plain_mirror, "_push_once", side_effect=bounded_push),
                mock.patch.object(plain_mirror, "SALVAGE_BATCH_SIZE", 2),
                mock.patch.object(plain_mirror.time, "sleep"),
            ):
                with self.assertRaisesRegex(RuntimeError, "failed for 1 ref"):
                    plain_mirror.sync_mirror(source, remote)
                self.assertEqual(
                    git("--git-dir", remote, "rev-parse", ref), partitions[1]
                )
                result = plain_mirror.sync_mirror(source, remote)
            self.assertEqual(result["status"], "verified")
            self.assertEqual(sent, [partitions[i] for i in (1, 3, 3, 4)])
            self.assertEqual(
                git("ls-remote", "--refs", remote), git("ls-remote", "--refs", source)
            )

    def test_archive_recovery_rejects_unrelated_or_non_linear_history(self):
        main = "refs/heads/main"
        ref = "refs/heads/salvage/archive/recovery"
        first, tip, base, other = (char * 40 for char in "abcd")
        expected = {main: base, ref: tip}
        left = f"{first} {base} salvage partition 1/2 of {other}"
        right = f"{tip} {first} salvage partition 2/2 of {other}"
        for current, log in (
            (other, [left, right]),
            (None, [left, right.replace(first, first + " " + other)]),
            (None, [left, right.replace("salvage partition", "ordinary commit")]),
            (None, [left, right.replace(first, other)]),
            (None, [left, right.replace("2/2", "1/2")]),
            (None, [left, right.replace("2/2", "3/2")]),
            (None, [left, right.replace("2/2", "2/3")]),
            (None, [left.replace("1/2", "1/3"), right.replace("2/2", "2/3")]),
            (None, [left, right.replace(other, base)]),
            (None, [left.replace("1/2", "1/1"), right.replace("2/2", "1/1")]),
            (None, [left.replace("1/2", "0/2"), right]),
        ):
            with (
                self.subTest(current=current, log=log),
                mock.patch.object(plain_mirror, "_refs", return_value={ref: current}),
                mock.patch.object(plain_mirror, "_git", return_value="\n".join(log)),
                mock.patch.object(plain_mirror, "_push_once") as push,
            ):
                self.assertFalse(
                    plain_mirror._resume_salvage("/none", "dst", expected, ref)
                )
                self.assertFalse(
                    plain_mirror._resume_salvage("/none", "dst", expected, main)
                )
                push.assert_not_called()


if __name__ == "__main__":
    unittest.main()
