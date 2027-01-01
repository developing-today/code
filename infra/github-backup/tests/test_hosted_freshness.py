#!/usr/bin/env python3
"""Hermetic tests for hosted_freshness.py (#15001 hosted probe).

Oracle: with fake fetchers, every leg of every repo is classified
exactly as the module docstring defines — fresh only on proof (head
equality for git legs, in-SLO timestamped proof for Drive bundles),
stale for a behind or over-SLO copy, missing for no copy,
failed for a check that could not run — and a leg's rollup across the
inventory distinguishes partial from stale. No network, no gh, no
rclone: the fetchers are the seam.

Run: python3 infra/github-backup/tests/test_hosted_freshness.py
"""

import os
import sys
import unittest
from datetime import datetime, timedelta, timezone

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "bin"))
import hosted_freshness as hf

NOW = datetime(2026, 11, 25, 12, 0, tzinfo=timezone.utc)
REPOS = ("developing-today/code", "developing-today/fleet")
HEAD_A = "a" * 40
HEAD_B = "b" * 40


def fetchers(**overrides):
    base = {
        "source_head": lambda repo: HEAD_A,
        "mirror_head": lambda repo: HEAD_A,
        "bundle": lambda repo: (HEAD_A, NOW - timedelta(hours=2)),
        "rehost_head": lambda repo: HEAD_A,
    }
    base.update(overrides)
    return base


def leg_status(report, leg, repo=None):
    entry = report["legs"][leg]
    if repo is None:
        return entry["status"]
    return entry["repos"][repo]["status"]


class AllFreshTests(unittest.TestCase):
    def test_all_legs_fresh_verdict_fresh(self):
        report = hf.build_report(REPOS, fetchers(), NOW, "run-1")
        self.assertEqual(report["verdict"], "fresh")
        for leg in (
            "source",
            "plain_mirror",
            "drive_bundles",
            "cloudflare_rehost",
        ):
            self.assertEqual(leg_status(report, leg), hf.FRESH, leg)
        self.assertEqual(report["probe"], "hosted-freshness:v1")
        self.assertEqual(report["run_id"], "run-1")
        for leg in ("plain_mirror", "drive_bundles", "cloudflare_rehost"):
            self.assertIn("slo_hours", report["legs"][leg])


class GitLegTests(unittest.TestCase):
    def test_mirror_behind_source_is_stale(self):
        report = hf.build_report(
            REPOS, fetchers(mirror_head=lambda repo: HEAD_B), NOW, "r"
        )
        self.assertEqual(leg_status(report, "plain_mirror", REPOS[0]), hf.STALE)
        self.assertEqual(leg_status(report, "plain_mirror"), hf.STALE)
        self.assertEqual(report["verdict"], "attention")

    def test_mirror_absent_is_missing(self):
        report = hf.build_report(
            REPOS, fetchers(mirror_head=lambda repo: None), NOW, "r"
        )
        self.assertEqual(leg_status(report, "plain_mirror", REPOS[0]), hf.MISSING)
        self.assertEqual(leg_status(report, "plain_mirror"), hf.MISSING)

    def test_mirror_check_error_is_failed_not_fresh(self):
        def boom(repo):
            raise RuntimeError("gh api 500")

        report = hf.build_report(REPOS, fetchers(mirror_head=boom), NOW, "r")
        self.assertEqual(leg_status(report, "plain_mirror", REPOS[0]), hf.FAILED)
        self.assertEqual(leg_status(report, "plain_mirror"), hf.FAILED)

    def test_one_repo_fresh_one_stale_rolls_up_partial(self):
        def mirror(repo):
            return HEAD_A if repo == REPOS[0] else HEAD_B

        report = hf.build_report(REPOS, fetchers(mirror_head=mirror), NOW, "r")
        self.assertEqual(leg_status(report, "plain_mirror"), hf.PARTIAL)

    def test_rehost_unpublished_is_missing(self):
        report = hf.build_report(
            REPOS, fetchers(rehost_head=lambda repo: None), NOW, "r"
        )
        self.assertEqual(leg_status(report, "cloudflare_rehost"), hf.MISSING)


class BundleLegTests(unittest.TestCase):
    def test_bundle_naming_source_head_within_slo_is_fresh(self):
        report = hf.build_report(REPOS, fetchers(), NOW, "r")
        entry = report["legs"]["drive_bundles"]["repos"][REPOS[0]]
        self.assertEqual(entry["status"], hf.FRESH)
        self.assertEqual(entry["copy_head"], HEAD_A)
        self.assertIn("bundle_at", entry)

    def test_bundle_naming_old_head_is_stale(self):
        old = (HEAD_B, NOW - timedelta(hours=1))
        report = hf.build_report(REPOS, fetchers(bundle=lambda repo: old), NOW, "r")
        self.assertEqual(leg_status(report, "drive_bundles", REPOS[0]), hf.STALE)

    def test_bundle_beyond_slo_is_stale_even_at_source_head(self):
        aged = (HEAD_A, NOW - timedelta(hours=30))
        report = hf.build_report(REPOS, fetchers(bundle=lambda repo: aged), NOW, "r")
        self.assertEqual(leg_status(report, "drive_bundles", REPOS[0]), hf.STALE)

    def test_no_bundle_is_missing(self):
        report = hf.build_report(REPOS, fetchers(bundle=lambda repo: None), NOW, "r")
        self.assertEqual(leg_status(report, "drive_bundles"), hf.MISSING)

    def test_newest_bundle_picks_latest_valid_object(self):
        entries = [
            {
                "Name": f"{HEAD_B}-{'c' * 64}.bundle",
                "ModTime": "2026-11-25T08:00:00Z",
                "IsDir": False,
            },
            {
                "Name": f"{HEAD_A}-{'d' * 64}.bundle",
                "ModTime": "2026-11-25T10:00:00Z",
                "IsDir": False,
            },
            {
                "Name": "not-a-bundle.txt",
                "ModTime": "2026-11-25T11:00:00Z",
                "IsDir": False,
            },
            {
                "Name": f"{HEAD_B}-{'e' * 64}.bundle",
                "ModTime": "2026-11-25T11:30:00Z",
                "IsDir": True,
            },
        ]
        head, mod = hf.newest_bundle(entries)
        self.assertEqual(head, HEAD_A)
        self.assertEqual(mod, datetime(2026, 11, 25, 10, 0, tzinfo=timezone.utc))


B = HEAD_B


class LagTests(unittest.TestCase):
    """A copy behind the source is judged by lag when a lag fetcher exists."""

    def lagging(self, hours, behind_by=3, relation="behind", calls=None):
        def lag(repo, copy_head, source_head):
            if calls is not None:
                calls.append((repo, copy_head, source_head))
            return {
                "relation": relation,
                "behind_by": behind_by,
                "moved_past_at": NOW - timedelta(hours=hours),
            }

        return lag

    def behind(self, lag, **overrides):
        base = dict(
            lag=lag,
            mirror_head=lambda repo: HEAD_B,
            rehost_head=lambda repo: HEAD_B,
            bundle=lambda repo: (HEAD_B, NOW - timedelta(hours=1)),
        )
        base.update(overrides)
        return hf.build_report(REPOS, fetchers(**base), NOW, "r")

    def test_copy_within_slo_lag_is_fresh_on_every_leg(self):
        calls = []
        report = self.behind(self.lagging(2, calls=calls))
        for leg in ("plain_mirror", "cloudflare_rehost", "drive_bundles"):
            entry = report["legs"][leg]["repos"][REPOS[0]]
            self.assertEqual(entry["status"], hf.FRESH, leg)
            self.assertEqual(entry["copy_head"], HEAD_B, leg)
            self.assertEqual(entry["behind_by"], 3, leg)
            self.assertEqual(entry["moved_past_at"], "2026-11-25T10:00:00Z", leg)
        self.assertEqual(report["verdict"], "fresh")
        # One compare per distinct copy head per repo, copy...source order.
        self.assertEqual(calls, [(r, HEAD_B, HEAD_A) for r in REPOS])

    def test_copy_lag_beyond_slo_is_stale(self):
        report = self.behind(self.lagging(30))
        for leg in ("plain_mirror", "cloudflare_rehost", "drive_bundles"):
            entry = report["legs"][leg]["repos"][REPOS[0]]
            self.assertEqual(entry["status"], hf.STALE, leg)
            self.assertIn("beyond the 26h SLO", entry["detail"], leg)

    def test_diverged_or_ahead_copy_is_stale(self):
        for relation in ("diverged", "ahead"):
            report = self.behind(self.lagging(1, relation=relation))
            entry = report["legs"]["plain_mirror"]["repos"][REPOS[0]]
            self.assertEqual(entry["status"], hf.STALE, relation)

    def test_diverged_or_ahead_copy_is_classified_diverged(self):
        # #18167 oracle: a copy holding source-foreign commits is
        # diverged, not merely stale — the classification and the
        # bot-commit suspect must be on the entry.
        for relation in ("diverged", "ahead"):
            report = self.behind(self.lagging(1, relation=relation))
            entry = report["legs"]["plain_mirror"]["repos"][REPOS[0]]
            self.assertEqual(entry["classification"], "diverged", relation)
            self.assertIn("DIVERGED", entry["detail"], relation)
            self.assertIn("bot-commit", entry["detail"], relation)

    def test_copy_head_unknown_to_source_is_stale(self):
        report = self.behind(lambda repo, copy_head, source_head: None)
        entry = report["legs"]["plain_mirror"]["repos"][REPOS[0]]
        self.assertEqual(entry["status"], hf.STALE)
        self.assertIn("not in the source", entry["detail"])

    def test_copy_head_unknown_to_source_is_classified_diverged(self):
        # #18167 oracle: compare 404 (source has never seen the copy
        # head) is divergence with the bot-commit suspect named.
        report = self.behind(lambda repo, copy_head, source_head: None)
        entry = report["legs"]["plain_mirror"]["repos"][REPOS[0]]
        self.assertEqual(entry["classification"], "diverged")
        self.assertIn("DIVERGED", entry["detail"])
        self.assertIn("bot-commit", entry["detail"])

    def test_behind_copy_is_not_classified_diverged(self):
        report = self.behind(self.lagging(30))
        entry = report["legs"]["plain_mirror"]["repos"][REPOS[0]]
        self.assertEqual(entry["status"], hf.STALE)
        self.assertNotIn("classification", entry)

    def test_compare_error_is_stale_not_fresh(self):
        def boom(repo, copy_head, source_head):
            raise RuntimeError("gh api 502")

        report = self.behind(boom)
        for leg in ("plain_mirror", "cloudflare_rehost", "drive_bundles"):
            entry = report["legs"][leg]["repos"][REPOS[0]]
            self.assertEqual(entry["status"], hf.STALE, leg)
            self.assertIn("lag unavailable", entry["detail"], leg)

    def test_unmeasurable_lag_is_stale(self):
        for behind_by in (0, None):
            report = self.behind(self.lagging(1, behind_by=behind_by))
            entry = report["legs"]["plain_mirror"]["repos"][REPOS[0]]
            self.assertEqual(entry["status"], hf.STALE, behind_by)

    def test_unmeasurable_lag_age_still_names_the_commit_count(self):
        # #25805 oracle (run 49411947466): the compare knew the code
        # plain mirror was 7,149 commits behind but could not walk a
        # first-parent line that long, so moved_past_at was None and
        # the report said only "lag unmeasurable" — the size of the
        # hole was invisible. The entry must stay stale and must name
        # the count and the measurement cap.
        def lag(repo, copy_head, source_head):
            return {"relation": "behind", "behind_by": 7149, "moved_past_at": None}

        report = self.behind(lag)
        entry = report["legs"]["plain_mirror"]["repos"][REPOS[0]]
        self.assertEqual(entry["status"], hf.STALE)
        self.assertEqual(entry["behind_by"], 7149)
        self.assertIn("7149 commit(s) behind", entry["detail"])
        self.assertIn("unmeasurable", entry["detail"])

    def test_lagging_bundle_beyond_modtime_slo_is_stale(self):
        report = self.behind(
            self.lagging(2), bundle=lambda repo: (HEAD_B, NOW - timedelta(hours=30))
        )
        entry = report["legs"]["drive_bundles"]["repos"][REPOS[0]]
        self.assertEqual(entry["status"], hf.STALE)
        self.assertIn("old, beyond the 26h SLO", entry["detail"])

    def test_no_compare_when_heads_match(self):
        calls = []
        report = hf.build_report(
            REPOS, fetchers(lag=self.lagging(1, calls=calls)), NOW, "r"
        )
        self.assertEqual(report["verdict"], "fresh")
        self.assertEqual(calls, [])

    def test_fetch_lag_refuses_non_sha_input(self):
        with self.assertRaises(RuntimeError):
            hf.fetch_lag("developing-today/code", "main", HEAD_A)

    def test_fetch_lag_maps_compare_answer(self):
        C = "c" * 40
        D = "d" * 40
        # Source A is a merge (first parent C) of a branch commit D that
        # was committed long before; C is the commit that left copy B
        # behind. The lag runs from C, not from the old branch commit.
        listing = "\n".join(
            [
                f"{D}\t{B}\t2026-11-20T00:00:00Z",
                f"{C}\t{B}\t2026-11-25T09:00:00Z",
                f"{HEAD_A}\t{C}\t2026-11-25T11:00:00Z",
            ]
        )
        calls = []

        def gh(args):
            calls.append(args)
            if "--paginate" in args:
                return listing
            return '{"status":"ahead","ahead_by":3}'

        original = hf._gh_text
        try:
            hf._gh_text = gh
            got = hf.fetch_lag("developing-today/code", B, HEAD_A)
            self.assertEqual(got["relation"], "behind")
            self.assertEqual(got["behind_by"], 3)
            self.assertEqual(
                got["moved_past_at"], datetime(2026, 11, 25, 9, tzinfo=timezone.utc)
            )

            hf._gh_text = lambda args: '{"status":"diverged","ahead_by":2}'
            got = hf.fetch_lag("developing-today/code", B, HEAD_A)
            self.assertEqual(got["relation"], "diverged")
            self.assertIsNone(got["moved_past_at"])

            def missing(args):
                raise RuntimeError("gh api failed: HTTP 404 Not Found")

            hf._gh_text = missing
            self.assertIsNone(hf.fetch_lag("developing-today/code", B, HEAD_A))
        finally:
            hf._gh_text = original
        self.assertTrue(any("--paginate" in args for args in calls))

    def test_lag_beyond_cap_is_unmeasurable(self):
        original = hf._gh_text
        try:
            hf._gh_text = lambda args: '{"status":"ahead","ahead_by":5000}'
            got = hf.fetch_lag("developing-today/code", B, HEAD_A)
        finally:
            hf._gh_text = original
        self.assertIsNone(got["moved_past_at"])

    def test_lag_above_old_cap_is_measured_within_slo(self):
        # Regression oracle: run 53146600164 had a 1,173-commit Drive
        # lag whose first-parent age was under the 26h SLO. Keep enough
        # compare rows to measure that lag instead of rejecting it at
        # the former 1,000-commit ceiling.
        count = 1173
        chain = [f"{i:040x}" for i in range(1, count)]
        rows = [(HEAD_A, chain[-1], NOW.isoformat())]
        rows.extend(
            (chain[index], chain[index - 1], NOW.isoformat())
            for index in range(len(chain) - 1, 0, -1)
        )
        rows.append((chain[0], B, (NOW - timedelta(hours=8)).isoformat()))
        listing = "\n".join(f"{sha}\t{parent}\t{when}" for sha, parent, when in rows)
        original = hf._gh_text
        try:
            hf._gh_text = lambda args: (
                listing
                if "--paginate" in args
                else '{"status":"ahead","ahead_by":1173}'
            )
            got = hf.fetch_lag("developing-today/code", B, HEAD_A)
        finally:
            hf._gh_text = original
        self.assertEqual(got["relation"], "behind")
        self.assertEqual(got["behind_by"], count)
        self.assertEqual(got["moved_past_at"], NOW - timedelta(hours=8))

    def test_first_parent_walk(self):
        C = "c" * 40
        t1 = datetime(2026, 11, 25, 9, tzinfo=timezone.utc)
        t2 = datetime(2026, 11, 25, 11, tzinfo=timezone.utc)
        rows = [(C, B, t1), (HEAD_A, C, t2)]
        self.assertEqual(hf.first_parent_moved_at(rows, B, HEAD_A), t1)
        # A line that leaves the rows without reaching the copy.
        self.assertIsNone(hf.first_parent_moved_at([(HEAD_A, C, t2)], B, HEAD_A))
        # A cycle never loops forever.
        self.assertIsNone(
            hf.first_parent_moved_at([(HEAD_A, C, t2), (C, HEAD_A, t1)], B, HEAD_A)
        )


class DriveBackendTests(unittest.TestCase):
    def test_only_drive_committed_bundle_paths_are_checked(self):
        original = hf._run
        calls = []

        def list_files(argv):
            calls.append(argv)
            return (
                '[{"Name":"'
                + HEAD_B
                + "-"
                + "c" * 64
                + '.bundle","Size":0,"ModTime":"2026-11-25T11:00:00Z"},'
                '{"Name":"'
                + HEAD_A
                + "-"
                + "d" * 64
                + '.bundle","Size":2048,"ModTime":"2026-11-25T10:00:00Z"}]'
            )

        try:
            hf._run = list_files
            fetch = hf.real_fetchers(hf.DEFAULT_DRIVE_BASE, "https://example.invalid")
            self.assertEqual(
                fetch["bundle"](REPOS[0]), (HEAD_A, NOW - timedelta(hours=2))
            )
        finally:
            hf._run = original

        self.assertEqual(
            calls,
            [
                [
                    "rclone",
                    "lsjson",
                    "--files-only",
                    f"gdrive:{hf.DEFAULT_DRIVE_BASE}/github-backup/cold-bundles/{REPOS[0]}/",
                ]
            ],
        )
        self.assertNotIn("d1_meta", fetch)


class SourceFailureTests(unittest.TestCase):
    def test_source_failure_fails_copy_legs(self):
        def boom(repo):
            raise RuntimeError("gh api unreachable")

        report = hf.build_report(REPOS, fetchers(source_head=boom), NOW, "r")
        for leg in ("plain_mirror", "drive_bundles", "cloudflare_rehost"):
            self.assertEqual(leg_status(report, leg, REPOS[0]), hf.FAILED, leg)
        self.assertEqual(leg_status(report, "source"), hf.FAILED)
        self.assertNotIn("d1_export", report["legs"])
        self.assertNotIn("r2_bundles", report["legs"])
        self.assertEqual(report["verdict"], "attention")


class RollupTests(unittest.TestCase):
    def test_rollup_matrix(self):
        self.assertEqual(hf.rollup([hf.FRESH, hf.FRESH]), hf.FRESH)
        self.assertEqual(hf.rollup([hf.MISSING, hf.MISSING]), hf.MISSING)
        self.assertEqual(hf.rollup([hf.FAILED, hf.FAILED]), hf.FAILED)
        self.assertEqual(hf.rollup([hf.FRESH, hf.STALE]), hf.PARTIAL)
        self.assertEqual(hf.rollup([hf.FRESH, hf.MISSING]), hf.PARTIAL)
        self.assertEqual(hf.rollup([hf.STALE, hf.MISSING]), hf.STALE)
        self.assertEqual(hf.rollup([hf.STALE, hf.FAILED]), hf.STALE)
        self.assertEqual(hf.rollup([]), hf.FAILED)


class CliTests(unittest.TestCase):
    def test_unknown_argument_is_usage_error(self):
        with self.assertRaises(SystemExit) as ctx:
            hf.parse_args(["--definitely-not-a-flag"])
        self.assertEqual(ctx.exception.code, 2)


if __name__ == "__main__":
    unittest.main(verbosity=2)
