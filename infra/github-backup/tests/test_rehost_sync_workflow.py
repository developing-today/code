#!/usr/bin/env python3
"""Static contract tests for github-backup-rehost-sync.yml (F12 / #32234).

Oracle: the event-driven rehost sync workflow is workflow_dispatch-only (no
pull_request, pull_request_target, merge_group, or schedule triggers), grants
contents: read only, coalesces per repo with cancel-in-progress: false, pins
every external action to the exact 40-hex commit SHAs used by sibling backup
workflows, separates R2_REHOST_* secrets from legacy R2_* secrets, avoids
direct shell interpolation of workflow inputs, and lists the exact FLEET_REPOS
allowlist.

Run: python3 infra/github-backup/tests/test_rehost_sync_workflow.py
"""

import pathlib
import re
import sys
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[3]
BIN = ROOT / "infra/github-backup/bin"
sys.path.insert(0, str(BIN))

from plain_mirror import FLEET_REPOS

WORKFLOW = ROOT / ".github/workflows/github-backup-rehost-sync.yml"
PUBLISHER = ROOT / ".github/workflows/github-backup-hosted-publisher.yml"
TESTS_WF = ROOT / ".github/workflows/github-backup-tests.yml"


class RehostSyncWorkflowTests(unittest.TestCase):
    def setUp(self):
        self.text = WORKFLOW.read_text(encoding="utf-8")

    def test_valid_yaml_if_pyyaml_installed(self):
        # Oracle: workflow parses cleanly as a YAML mapping with required top-level keys.
        try:
            import yaml
        except ImportError:
            self.skipTest("PyYAML not installed in stdlib environment")
        data = yaml.safe_load(self.text)
        self.assertIsInstance(data, dict)
        # PyYAML parses bare `on` as boolean True.
        triggers = data.get("on", data.get(True))
        self.assertEqual(set(triggers.keys()), {"workflow_dispatch"})
        self.assertEqual(data.get("permissions"), {"contents": "read"})
        self.assertEqual(data["concurrency"]["cancel-in-progress"], False)

    def test_dispatch_only_no_pr_or_schedule_trigger(self):
        # Oracle: workflow_dispatch is the sole trigger; no PR/merge_group/cron triggers.
        self.assertRegex(self.text, r"(?m)^on:\n  workflow_dispatch:\n")
        for forbidden in (
            "pull_request:",
            "pull_request_target:",
            "merge_group:",
            "schedule:",
            "cron:",
        ):
            self.assertNotRegex(self.text, rf"(?m)^\s*{re.escape(forbidden)}")

    def test_permissions_and_coalescing_concurrency(self):
        # Oracle: least-privilege contents: read and per-repo coalesced queue.
        self.assertRegex(self.text, r"(?m)^permissions:\n  contents: read$")
        self.assertNotIn("contents: write", self.text)
        self.assertRegex(
            self.text,
            r"(?m)^concurrency:\n  group: github-backup-rehost-sync-\$\{\{ inputs\.repo \}\}\n  cancel-in-progress: false$",
        )
        self.assertIn(
            "if: github.repository == 'developing-today/code' && github.ref == 'refs/heads/main'",
            self.text,
        )

    def test_actions_are_sha_pinned_matching_sibling_workflows(self):
        # Oracle: every uses: is pinned to a 40-hex commit SHA matching the
        # canonical pins already approved in sibling github-backup workflows.
        uses = re.findall(r"(?m)^\s*(?:- )?uses: (\S+)", self.text)
        self.assertGreaterEqual(len(uses), 2)
        sibling_text = (
            PUBLISHER.read_text(encoding="utf-8")
            + "\n"
            + TESTS_WF.read_text(encoding="utf-8")
        )
        sibling_pins = {}
        for ref in re.findall(r"(?m)^\s*(?:- )?uses: (\S+)", sibling_text):
            action, sha = ref.split("@", 1)
            sibling_pins[action] = sha
        for ref in uses:
            self.assertRegex(ref, r"^[\w.-]+/[\w./-]+@[0-9a-f]{40}$")
            action, sha = ref.split("@", 1)
            self.assertIn(action, sibling_pins)
            self.assertEqual(sha, sibling_pins[action])

    def test_repo_allowlist_matches_fleet_repos(self):
        # Oracle: dispatch choice options match plain_mirror.FLEET_REPOS exactly.
        block = re.search(r"(?ms)^      repo:\n(.*?)(?=^      incremental:)", self.text)
        self.assertIsNotNone(block)
        options = re.findall(r"(?m)^          - (\S+)$", block.group(1))
        self.assertEqual(tuple(options), FLEET_REPOS)

    def test_r2_rehost_secret_separation_and_no_shell_input_interpolation(self):
        # Oracle: uses only R2_REHOST_* secrets (never legacy R2_*), sets
        # bucket-scoped rclone flags, and never interpolates inputs.* in run:.
        self.assertIn("secrets.R2_REHOST_ACCESS_KEY_ID", self.text)
        self.assertIn("secrets.R2_REHOST_SECRET_ACCESS_KEY", self.text)
        self.assertNotIn("secrets.R2_ACCESS_KEY_ID", self.text)
        self.assertNotIn("secrets.R2_SECRET_ACCESS_KEY", self.text)
        self.assertIn("RCLONE_CONFIG_R2BAK_REGION: auto", self.text)
        self.assertIn('RCLONE_CONFIG_R2BAK_NO_CHECK_BUCKET: "true"', self.text)
        self.assertIn("GITHUB_STEP_SUMMARY", self.text)
        self.assertIn("Remove ephemeral backup root", self.text)

        # Ensure ${{ inputs.* }} never appears inside run: script bodies.
        for match in re.finditer(
            r"(?m)^        run: \|\n((?:          .*\n|\s*\n)*)", self.text
        ):
            self.assertNotIn("${{ inputs.", match.group(1))

    def test_invokes_expected_drivers_in_order(self):
        # Oracle: seed -> fetch_pr_metadata -> publish -> verify -> cleanup order preserved.
        seed = self.text.index("infra/github-backup/bin/hosted_seed_fleet.py")
        fetch_meta = self.text.index("infra/github-backup/bin/fetch_pr_metadata.py")
        pub = self.text.index("infra/github-backup/bin/rehost_publish.py")
        ver = self.text.index("infra/github-backup/bin/verify_rehost_clones.py")
        clean = self.text.index("Remove ephemeral backup root")
        self.assertLess(seed, fetch_meta)
        self.assertLess(fetch_meta, pub)
        self.assertLess(pub, ver)
        self.assertLess(ver, clean)
        self.assertIn("--source-provenance github-hosted-sync", self.text)
        self.assertIn("--stale-after-seconds 3600", self.text)
        self.assertIn("--incremental", self.text)
        self.assertIn("--include-pull-refs", self.text)

    def test_pr_body_preservation_and_pulls_meta_pipeline_wiring(self):
        # Oracle (#32402): workflow preserves PR body, uses github.token for public
        # REST reads, wires fetch_pr_metadata.py -> rehost_publish.py --pulls-meta-dir,
        # and verifies live API parity via verify_rehost_clones.py --check-api.
        self.assertIn('"body": pr.get("body")', self.text)
        self.assertIn("GH_TOKEN: ${{ github.token }}", self.text)
        self.assertIn("--pulls-meta-dir", self.text)
        self.assertIn("--pulls-meta-summary", self.text)
        self.assertIn("--check-api", self.text)
        self.assertIn("--publish-summary", self.text)
        self.assertIn("--expected-generation-id", self.text)

    def test_incremental_default_true_with_false_rollback_and_pr_pagination(self):
        # Oracle: M3 conjunctive delta selection is live on git.security.cab, so
        # incremental defaults to true while keeping `--incremental` conditional on
        # INCREMENTAL=true for explicit `incremental: false` full-pack rollback;
        # PR metadata pagination restricts Link rel=next strictly to the target
        # repo /pulls endpoint while matching rel case-insensitively.
        import io
        import json
        import textwrap
        import urllib.request
        from unittest.mock import patch

        inc_block = re.search(
            r"(?ms)^      incremental:\n(.*?)(?=^      include_pull_refs:)", self.text
        )
        self.assertIsNotNone(inc_block)
        self.assertRegex(inc_block.group(1), r"(?m)^        type: boolean$")
        self.assertRegex(inc_block.group(1), r"(?m)^        default: true$")
        self.assertIn('if [ "$INCREMENTAL" = "true" ]; then', self.text)
        self.assertIn("state=open", self.text)
        self.assertIn("state=closed", self.text)

        fn_match = re.search(
            r"(?ms)(^          def iter_pages\(.*?^                  url = next_url\n)",
            self.text,
        )
        self.assertIsNotNone(fn_match)
        fn_src = textwrap.dedent(fn_match.group(1))
        repo = "org/repo"
        ns = {
            "json": json,
            "re": re,
            "urllib": urllib,
            "headers": {},
            "repo": repo,
        }
        exec(compile(fn_src, "<workflow-iter-pages>", "exec"), ns)
        iter_pages = ns["iter_pages"]

        def run_case(link_header):
            visited = []

            class FakeResp(io.BytesIO):
                def __init__(self, body, headers):
                    super().__init__(body)
                    self.headers = headers

                def __enter__(self):
                    return self

                def __exit__(self, *_a):
                    self.close()

            def fake_urlopen(req, timeout=30):
                visited.append(req.full_url)
                hdrs = {"Link": link_header} if len(visited) == 1 else {}
                return FakeResp(json.dumps([{"number": len(visited)}]).encode(), hdrs)

            with patch.object(urllib.request, "urlopen", side_effect=fake_urlopen):
                pages = list(
                    iter_pages(
                        f"https://api.github.com/repos/{repo}/pulls?state=open&per_page=100",
                        max_pages=5,
                    )
                )
            return len(pages), visited

        for blocked in (
            '<https://evil.example/repos/org/repo/pulls?page=2>; rel="next"',
            '<http://api.github.com/repos/org/repo/pulls?page=2>; rel="next"',
            '<https://api.github.com/repos/OTHER/PRIVATE/pulls?page=2>; rel="next"',
            '<https://api.github.com/repos/org/repo/pulls2?page=2>; rel="next"',
            '<https://api.github.com/repos/org/repo/pulls/123>; rel="next"',
            '<https://api.github.com/repos/org/repo/pulls?page=2>; rel="next-page"',
            '<http://api.github.com/repositories/627308783/pulls?page=2>; rel="next"',
            '<https://api.github.com/repositories/0/pulls?page=2>; rel="next"',
            '<https://api.github.com/repositories/abc/pulls?page=2>; rel="next"',
            '<https://api.github.com/repositories/627308783/issues?page=2>; rel="next"',
        ):
            with self.subTest(blocked=blocked):
                count, visited = run_case(blocked)
                self.assertEqual(count, 1)
                self.assertEqual(len(visited), 1)

        for allowed in (
            '<https://api.github.com/repos/org/repo/pulls?page=2>; rel="next"',
            '<https://api.github.com/repos/org/repo/pulls?page=2>; REL="next"',
            "<https://api.github.com/repos/org/repo/pulls?page=2>; rel=next",
            '<https://api.github.com/repos/org/repo/pulls>; rel=next; title="p2"',
            '<https://api.github.com/repositories/627308783/pulls?state=open&per_page=100&page=2>; rel="next"',
            '<https://api.github.com/repositories/627308783/pulls>; rel="next"',
        ):
            with self.subTest(allowed=allowed):
                count, visited = run_case(allowed)
                self.assertEqual(count, 2)
                self.assertEqual(len(visited), 2)

        # When base.repo.id is observed in page 1, a mismatched /repositories/<other_id>/pulls is blocked!
        visited_mismatch = []

        class IdResp(io.BytesIO):
            def __init__(self, body, headers):
                super().__init__(body)
                self.headers = headers

            def __enter__(self):
                return self

            def __exit__(self, *_a):
                self.close()

        def fake_urlopen_id(req, timeout=30):
            visited_mismatch.append(req.full_url)
            hdrs = (
                {
                    "Link": '<https://api.github.com/repositories/999999/pulls?page=2>; rel="next"'
                }
                if len(visited_mismatch) == 1
                else {}
            )
            return IdResp(
                json.dumps(
                    [{"number": 1, "base": {"repo": {"id": 627308783}}}]
                ).encode(),
                hdrs,
            )

        with patch.object(urllib.request, "urlopen", side_effect=fake_urlopen_id):
            pages = list(
                iter_pages(
                    f"https://api.github.com/repos/{repo}/pulls?state=open&per_page=100",
                    max_pages=5,
                )
            )
        self.assertEqual(len(pages), 1)
        self.assertEqual(len(visited_mismatch), 1)

    def test_pr_visibility_normalization_for_deleted_fork_and_base_repo(self):
        # Oracle (Reviewer B2 / Challenger BLOCKING-2): deleted forks (head.repo=None)
        # MUST NEVER be stamped visibility="public" (must be "unknown" on public base,
        # "private" on private base, and propagate non-public base_repo visibility).
        import io
        import json
        import tempfile
        import textwrap
        import urllib.request
        from unittest.mock import patch

        py_match = re.search(
            r"(?ms)^          python3 - \"\$SYNC_REPO\" \"\$meta_path\" <<'PY'\n(.*?)\n          PY$",
            self.text,
        )
        self.assertIsNotNone(py_match)
        script_src = textwrap.dedent(py_match.group(1))

        sample_prs = [
            {
                "number": 1,
                "title": "Normal public",
                "body": "Body",
                "state": "open",
                "head": {
                    "ref": "feat",
                    "sha": "1" * 40,
                    "repo": {
                        "full_name": "org/repo",
                        "private": False,
                        "visibility": "public",
                    },
                },
                "base": {
                    "ref": "main",
                    "repo": {
                        "id": 10,
                        "full_name": "org/repo",
                        "private": False,
                        "visibility": "public",
                    },
                },
            },
            {
                "number": 2,
                "title": "Deleted fork on public base",
                "body": "Body",
                "state": "open",
                "head": {"ref": "ghost", "sha": "2" * 40, "repo": None},
                "base": {
                    "ref": "main",
                    "repo": {
                        "id": 10,
                        "full_name": "org/repo",
                        "private": False,
                        "visibility": "public",
                    },
                },
            },
            {
                "number": 3,
                "title": "Deleted fork on private base",
                "body": "Secret",
                "state": "open",
                "head": {"ref": "ghost", "sha": "3" * 40, "repo": None},
                "base": {
                    "ref": "main",
                    "repo": {
                        "id": 10,
                        "full_name": "org/repo",
                        "private": True,
                        "visibility": "private",
                    },
                },
            },
            {
                "number": 4,
                "title": "Deleted fork on internal base",
                "body": "Internal",
                "state": "open",
                "head": {"ref": "ghost", "sha": "4" * 40, "repo": None},
                "base": {
                    "ref": "main",
                    "repo": {
                        "id": 10,
                        "full_name": "org/repo",
                        "private": False,
                        "visibility": "internal",
                    },
                },
            },
            {
                "number": 5,
                "title": "Public head on internal base",
                "body": "Internal",
                "state": "open",
                "head": {
                    "ref": "f",
                    "sha": "5" * 40,
                    "repo": {
                        "full_name": "org/repo",
                        "private": False,
                        "visibility": "public",
                    },
                },
                "base": {
                    "ref": "main",
                    "repo": {
                        "id": 10,
                        "full_name": "org/repo",
                        "private": False,
                        "visibility": "internal",
                    },
                },
            },
        ]

        class FakeResp(io.BytesIO):
            def __init__(self, body):
                super().__init__(body)
                self.headers = {}

            def __enter__(self):
                return self

            def __exit__(self, *_a):
                self.close()

        def fake_urlopen(req, timeout=30):
            if "state=open" in req.full_url:
                return FakeResp(json.dumps(sample_prs).encode("utf-8"))
            return FakeResp(b"[]")

        with tempfile.TemporaryDirectory() as tmp:
            out_path = pathlib.Path(tmp) / "pulls-meta.json"
            with (
                patch.object(urllib.request, "urlopen", side_effect=fake_urlopen),
                patch.object(sys, "argv", ["workflow.py", "org/repo", str(out_path)]),
            ):
                exec(
                    compile(script_src, "<workflow-pulls-meta>", "exec"),
                    {"__name__": "__main__"},
                )
            doc = json.loads(out_path.read_text(encoding="utf-8"))
            by_num = {p["number"]: p for p in doc["pulls"]}
            self.assertEqual(by_num[1]["visibility"], "public")
            self.assertFalse(by_num[1]["private"])
            self.assertEqual(by_num[2]["visibility"], "unknown")
            self.assertFalse(by_num[2]["private"])
            self.assertTrue(by_num[2]["is_fork"])
            self.assertEqual(by_num[3]["visibility"], "private")
            self.assertTrue(by_num[3]["private"])
            self.assertEqual(by_num[4]["visibility"], "internal")
            self.assertEqual(by_num[5]["visibility"], "internal")


if __name__ == "__main__":
    unittest.main()
