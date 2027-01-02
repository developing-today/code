#!/usr/bin/env python3
"""Hermetic tests for fetch_pr_metadata.py (#32402, #3352).

Oracles:
- Strict #3352 CLI contract: unknown flags, stray positionals, missing values,
  bad repo/token-env/api-base/integer args exit 2 BEFORE any disk or network
  side effect; `--dry-run` writes zero files.
- Public-only fail-closed guard (#32402):
  * Private or non-public repo from `GET /repos/<repo>` stops immediately with
    `purge_all_pulls_meta: True`, zero PR endpoint calls, and all PR numbers
    in `skipped_non_public_numbers`.
  * Private / `head_repo_private` / non-public PRs are skipped without API
    requests and listed in `skipped_non_public_numbers`.
- Exact 5 GitHub REST endpoints per selected PR (`issues/<N>/comments`,
  `pulls/<N>/comments`, `pulls/<N>/reviews`, `commits/<sha>/check-runs`,
  `commits/<sha>/status`), prioritized open-then-closed by `gh_updated_at` DESC,
  bounded by `--max-prs`, `--max-pages-per-resource`, and `--min-rate-remaining`.
- Honest completeness (`complete` only on zero truncation & zero HTTP errors;
  `partial` on page-cap truncation or non-fatal HTTP error; never fabricates
  manifests for rate-limit-skipped PRs).
- Privacy sanitization (#32402): strips/omits signed URLs (`X-Amz-Signature`,
  `sig=`, `token=`, `pipelines.actions.githubusercontent.com`,
  `/actions/runs/.../logs`), emails, headers, and tokens.

Run: python3 infra/github-backup/tests/test_fetch_pr_metadata.py
"""

from __future__ import annotations

import http.server
import io
import json
import os
import sys
import tempfile
import threading
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path

BIN = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "bin"))
sys.path.insert(0, BIN)

import fetch_pr_metadata

SHA_1 = "1" * 40
SHA_2 = "2" * 40
SHA_3 = "3" * 40


class MockGitHubServer:
    """Thread-backed local HTTP server simulating GitHub REST API responses."""

    def __init__(self, responder):
        self.responder = responder
        self.requests: list[str] = []
        self.auth_headers: list[str | None] = []
        outer = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                outer.requests.append(self.path)
                outer.auth_headers.append(self.headers.get("Authorization"))
                status, headers, payload = outer.responder(self.path, self.headers)
                body = json.dumps(payload).encode("utf-8")
                self.send_response(status)
                self.send_header("Content-Type", "application/json")
                for k, v in (headers or {}).items():
                    self.send_header(k, str(v))
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, _fmt, *_args):
                pass

        self.server = http.server.HTTPServer(("127.0.0.1", 0), Handler)
        self.port = self.server.server_address[1]
        self.base_url = f"http://127.0.0.1:{self.port}"
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()

    def close(self):
        self.server.shutdown()
        self.server.server_close()


class FetchPrMetadataTests(unittest.TestCase):
    def test_strict_cli_rejects_bad_args_exit_2_before_side_effects(self):
        # Oracle (#3352): unaccounted/invalid CLI arguments exit 2 before disk/HTTP.
        with tempfile.TemporaryDirectory() as tmp:
            out_dir = Path(tmp) / "must-not-exist"
            summary = Path(tmp) / "summary.json"
            cases = [
                ["--unknown"],
                ["stray"],
                ["--repo"],
                ["--repo", "bad", "--pulls-json", "p.json", "--dry-run"],
                ["--repo", "o/r", "--dry-run"],
                ["--repo", "o/r", "--pulls-json", "p.json"],
                [
                    "--repo",
                    "o/r",
                    "--pulls-json",
                    "p.json",
                    "--dry-run",
                    "--token-env",
                    "123-BAD",
                ],
                [
                    "--repo",
                    "o/r",
                    "--pulls-json",
                    "p.json",
                    "--dry-run",
                    "--api-base",
                    "ftp://example.com",
                ],
                [
                    "--repo",
                    "o/r",
                    "--pulls-json",
                    "p.json",
                    "--dry-run",
                    "--max-pages-per-resource",
                    "0",
                ],
                [
                    "--repo",
                    "o/r",
                    "--pulls-json",
                    "p.json",
                    "--dry-run",
                    "--max-prs",
                    "-5",
                ],
                [
                    "--repo",
                    "o/r",
                    "--pulls-json",
                    "p.json",
                    "--dry-run",
                    "--min-rate-remaining",
                    "-1",
                ],
                [
                    "--repo",
                    "o/r",
                    "--pulls-json",
                    "p.json",
                    "--dry-run",
                    "--dry-run=1",
                ],
                [
                    "--repo",
                    "o/r",
                    "--pulls-json",
                    "p.json",
                    "--dry-run",
                    "--summary-json",
                    "",
                ],
                [
                    "--repo",
                    "o/r",
                    "--pulls-json",
                    "p.json",
                    "--dry-run",
                    "--token-env",
                    "",
                ],
                [
                    "--repo",
                    "",
                    "--pulls-json",
                    "p.json",
                    "--dry-run",
                ],
            ]
            for argv in cases:
                with self.subTest(argv=argv):
                    with redirect_stderr(io.StringIO()):
                        rc = fetch_pr_metadata.main(argv)
                    self.assertEqual(rc, 2)
                    self.assertFalse(out_dir.exists())
                    self.assertFalse(summary.exists())

    def test_private_repo_fails_closed_and_sets_purge_all_pulls_meta(self):
        # Oracle (#32402): private repo stops after GET /repos/<repo>, exports 0
        # manifests, marks all PRs skipped_non_public, and sets purge_all_pulls_meta=True.
        def respond(path, _headers):
            if path == "/repos/owner/secret":
                return (
                    200,
                    {"X-RateLimit-Remaining": "900"},
                    {
                        "full_name": "owner/secret",
                        "private": True,
                        "visibility": "private",
                    },
                )
            raise AssertionError(f"must not fetch PR endpoint on private repo: {path}")

        srv = MockGitHubServer(respond)
        self.addCleanup(srv.close)

        with tempfile.TemporaryDirectory() as tmp:
            pulls_json = Path(tmp) / "pulls.json"
            out_dir = Path(tmp) / "out"
            summary_json = Path(tmp) / "summary.json"
            pulls_json.write_text(
                json.dumps(
                    {
                        "pulls": [
                            {"number": 5, "visibility": "public", "head_sha": SHA_1},
                            {"number": 6, "visibility": "public", "head_sha": SHA_2},
                        ]
                    }
                ),
                encoding="utf-8",
            )
            stdout = io.StringIO()
            with redirect_stdout(stdout):
                rc = fetch_pr_metadata.main(
                    [
                        "--repo",
                        "owner/secret",
                        "--pulls-json",
                        str(pulls_json),
                        "--output-dir",
                        str(out_dir),
                        "--summary-json",
                        str(summary_json),
                        "--api-base",
                        srv.base_url,
                    ]
                )
            self.assertEqual(rc, 0)
            self.assertEqual(srv.requests, ["/repos/owner/secret"])
            doc = json.loads(summary_json.read_text(encoding="utf-8"))
            self.assertTrue(doc["purge_all_pulls_meta"])
            self.assertEqual(doc["repo_visibility"], "private")
            self.assertEqual(doc["exported_count"], 0)
            self.assertEqual(doc["skipped_non_public_numbers"], [5, 6])
            self.assertFalse((out_dir / "owner" / "secret").exists())

    def test_fetches_exact_5_endpoints_prioritizes_sanitizes_and_writes_manifests(self):
        # Oracle (#32402): prioritizes open PRs DESC then closed PRs DESC up to
        # --max-prs, skips private PRs, fetches all 5 REST endpoints, strips signed
        # URLs & emails, and writes atomic public manifests via export_pr_metadata.
        def respond(path, _headers):
            hdrs = {"X-RateLimit-Remaining": "850"}
            if path == "/repos/owner/repo":
                return 200, hdrs, {"private": False, "visibility": "public"}
            if path.startswith("/repos/owner/repo/issues/20/comments"):
                return (
                    200,
                    hdrs,
                    [
                        {
                            "id": 1001,
                            "body": (
                                "See logs https://pipelines.actions.githubusercontent.com/abc?sig=secret123 "
                                "and `https://objects.githubusercontent.com` "
                                "and https://pipelinesghubeus23.actions.githubusercontent.com/run/1 "
                                "and contact alice.secret@corp.internal or mailto:bob@private.org "
                                "and https://github.com/owner/repo/issues/1"
                            ),
                            "user": {"login": "alice", "email": "alice@private.local"},
                            "html_url": "https://github.com/owner/repo/pull/20#issuecomment-1001",
                            "created_at": "2026-12-30T10:00:00Z",
                            "updated_at": "2026-12-30T10:05:00Z",
                        }
                    ],
                )
            if path.startswith("/repos/owner/repo/pulls/20/comments"):
                return (
                    200,
                    hdrs,
                    [
                        {
                            "id": 2001,
                            "body": "check line",
                            "user": {"login": "bob"},
                            "html_url": "https://github.com/owner/repo/pull/20#discussion_r2001",
                            "path": "a/b.py",
                            "original_line": 17,
                            "side": "RIGHT",
                            "commit_id": SHA_1,
                            "in_reply_to_id": 1999,
                            "created_at": "2026-12-30T11:00:00Z",
                            "updated_at": "2026-12-30T11:00:00Z",
                        }
                    ],
                )
            if path.startswith("/repos/owner/repo/pulls/20/reviews"):
                return (
                    200,
                    hdrs,
                    [
                        {
                            "id": 3001,
                            "state": "APPROVED",
                            "body": "LGTM",
                            "user": {"login": "carol"},
                            "commit_id": SHA_1,
                            "html_url": "https://github.com/owner/repo/pull/20#pullrequestreview-3001",
                            "submitted_at": "2026-12-30T12:00:00Z",
                        }
                    ],
                )
            if path.startswith(f"/repos/owner/repo/commits/{SHA_1}/check-runs"):
                return (
                    200,
                    hdrs,
                    {
                        "total_count": 1,
                        "check_runs": [
                            {
                                "id": 4001,
                                "name": "unit-tests",
                                "app": {"slug": "github-actions"},
                                "status": "completed",
                                "conclusion": "success",
                                "output": {
                                    "title": "All green",
                                    "summary": "Download: https://example.com/file?X-Amz-Signature=deadbeef",
                                },
                                "details_url": "https://github.com/owner/repo/actions/runs/999/logs",
                                "started_at": "2026-12-30T12:01:00Z",
                                "completed_at": "2026-12-30T12:02:00Z",
                                "head_sha": SHA_1,
                            }
                        ],
                    },
                )
            if path.startswith(f"/repos/owner/repo/commits/{SHA_1}/status"):
                return (
                    200,
                    hdrs,
                    {
                        "state": "success",
                        "sha": SHA_1,
                        "statuses": [
                            {
                                "id": 5001,
                                "context": "ci/lint",
                                "state": "success",
                                "description": "Lint passed",
                                "target_url": "https://ci.example.org/build/42?token=leaked",
                                "created_at": "2026-12-30T12:03:00Z",
                                "updated_at": "2026-12-30T12:04:00Z",
                            }
                        ],
                    },
                )
            if "/issues/10/" in path or "/pulls/10/" in path:
                return 200, hdrs, []
            if f"/commits/{SHA_2}/check-runs" in path:
                return 200, hdrs, {"total_count": 0, "check_runs": []}
            if f"/commits/{SHA_2}/status" in path:
                return 200, hdrs, {"state": "pending", "sha": SHA_2, "statuses": []}
            return 404, hdrs, {"message": "not found"}

        srv = MockGitHubServer(respond)
        self.addCleanup(srv.close)

        with tempfile.TemporaryDirectory() as tmp:
            pulls_json = Path(tmp) / "pulls.json"
            out_dir = Path(tmp) / "out"
            summary_json = Path(tmp) / "summary.json"
            pulls_json.write_text(
                json.dumps(
                    {
                        "pulls": [
                            # Closed PR (should rank AFTER open PRs)
                            {
                                "number": 10,
                                "state": "closed",
                                "head_repo": "owner/repo",
                                "visibility": "public",
                                "head_sha": SHA_2,
                                "gh_updated_at": "2026-12-31T09:00:00Z",
                            },
                            # Open PR (newest open -> #1 selected)
                            {
                                "number": 20,
                                "state": "open",
                                "head_repo": "owner/repo",
                                "visibility": "public",
                                "head_sha": SHA_1,
                                "gh_updated_at": "2026-12-30T08:00:00Z",
                            },
                            # Older closed PR (excluded by --max-prs=2)
                            {
                                "number": 5,
                                "state": "closed",
                                "head_repo": "owner/repo",
                                "visibility": "public",
                                "head_sha": SHA_3,
                                "gh_updated_at": "2026-12-01T00:00:00Z",
                            },
                            # Private fork PR (must be skipped & recorded)
                            {
                                "number": 99,
                                "state": "open",
                                "head_repo": "priv/repo",
                                "head_repo_private": True,
                                "visibility": "private",
                                "head_sha": SHA_3,
                                "gh_updated_at": "2026-12-31T10:00:00Z",
                            },
                        ]
                    }
                ),
                encoding="utf-8",
            )
            with redirect_stdout(io.StringIO()):
                rc = fetch_pr_metadata.main(
                    [
                        "--repo",
                        "owner/repo",
                        "--pulls-json",
                        str(pulls_json),
                        "--output-dir",
                        str(out_dir),
                        "--summary-json",
                        str(summary_json),
                        "--api-base",
                        srv.base_url,
                        "--max-prs",
                        "2",
                    ]
                )
            self.assertEqual(rc, 0)
            summary = json.loads(summary_json.read_text(encoding="utf-8"))
            self.assertEqual(summary["exported_numbers"], [20, 10])
            self.assertEqual(summary["complete_numbers"], [20, 10])
            self.assertEqual(summary["partial_numbers"], [])
            self.assertEqual(summary["skipped_non_public_numbers"], [99])
            self.assertFalse(any("/99/" in p for p in srv.requests))

            manifest20 = json.loads(
                (out_dir / "owner" / "repo" / "pulls-meta" / "20.json").read_text(
                    encoding="utf-8"
                )
            )
            self.assertEqual(manifest20["completeness"], "complete")
            self.assertEqual(manifest20["head_sha"], SHA_1)
            self.assertEqual(len(manifest20["comments"]), 2)
            # Signed URL stripped in text; normal URL kept; email omitted
            raw_json = json.dumps(manifest20)
            self.assertNotIn("secret123", raw_json)
            self.assertNotIn("deadbeef", raw_json)
            self.assertNotIn("leaked", raw_json)
            self.assertNotIn("alice@private.local", raw_json)
            self.assertNotIn("objects.githubusercontent.com", raw_json)
            self.assertNotIn(
                "pipelinesghubeus23.actions.githubusercontent.com", raw_json
            )
            self.assertNotIn("alice.secret@corp.internal", raw_json)
            self.assertNotIn("bob@private.org", raw_json)
            self.assertIn("`[redacted-url]`", manifest20["comments"][0]["body"])
            self.assertIn("[redacted-email]", manifest20["comments"][0]["body"])
            self.assertIn(
                "https://github.com/owner/repo/issues/1",
                manifest20["comments"][0]["body"],
            )
            # Review comment preserves original_line + thread_id
            rev_c = manifest20["comments"][1]
            self.assertEqual(rev_c["kind"], "review")
            self.assertEqual(rev_c["line"], 17)
            self.assertEqual(rev_c["thread_id"], "1999")
            # Both check_run and commit status mapped cleanly; forbidden details_url -> None
            checks = {c["source"]: c for c in manifest20["checks"]}
            self.assertEqual(set(checks.keys()), {"check_run", "status"})
            self.assertIsNone(checks["check_run"]["details_url"])
            self.assertIsNone(checks["status"]["details_url"])
            self.assertEqual(checks["status"]["name"], "ci/lint")
            self.assertEqual(checks["status"]["status"], "completed")
            self.assertEqual(checks["status"]["conclusion"], "success")
            self.assertEqual(checks["status"]["summary"], "Lint passed")

    def test_honest_partial_on_truncation_http_error_and_rate_limit_stop(self):
        # Oracle (#32402): page-cap truncation or HTTP 403/404 produces completeness="partial"
        # (never "complete"), and rate-limit exhaustion stops cleanly without writing
        # fake manifests for unfetched PRs.
        srv_ref = {}

        def respond(path, _headers):
            base = srv_ref["srv"].base_url
            if path == "/repos/owner/repo":
                return (
                    200,
                    {"X-RateLimit-Remaining": "500"},
                    {"private": False, "visibility": "public"},
                )
            # PR #1: comments hit page cap (max_pages=1 but Link has rel="next")
            if path == "/repos/owner/repo/issues/1/comments?per_page=100":
                return (
                    200,
                    {
                        "X-RateLimit-Remaining": "400",
                        "Link": f'<{base}/repos/owner/repo/issues/1/comments?per_page=100&page=2>; rel="next"',
                    },
                    [{"id": 1, "body": "p1", "user": {"login": "a"}}],
                )
            if path.startswith("/repos/owner/repo/pulls/1/"):
                return 200, {"X-RateLimit-Remaining": "400"}, []
            if path.startswith(f"/repos/owner/repo/commits/{SHA_1}/check-runs"):
                return 200, {"X-RateLimit-Remaining": "400"}, {"check_runs": []}
            if path.startswith(f"/repos/owner/repo/commits/{SHA_1}/status"):
                return (
                    200,
                    {"X-RateLimit-Remaining": "400"},
                    {"sha": SHA_1, "statuses": []},
                )
            # PR #2: check-runs returns HTTP 403 -> partial, AND rate limit drops below 100!
            if path.startswith("/repos/owner/repo/issues/2/") or path.startswith(
                "/repos/owner/repo/pulls/2/"
            ):
                return 200, {"X-RateLimit-Remaining": "200"}, []
            if path.startswith(f"/repos/owner/repo/commits/{SHA_2}/check-runs"):
                return 403, {"X-RateLimit-Remaining": "50"}, {"message": "forbidden"}
            if path.startswith(f"/repos/owner/repo/commits/{SHA_2}/status"):
                return (
                    200,
                    {"X-RateLimit-Remaining": "50"},
                    {"sha": SHA_2, "statuses": []},
                )
            raise AssertionError(
                f"PR #3 must not be fetched after rate limit dropped: {path}"
            )

        srv = MockGitHubServer(respond)
        srv_ref["srv"] = srv
        self.addCleanup(srv.close)

        with tempfile.TemporaryDirectory() as tmp:
            out_dir = Path(tmp) / "out"
            pulls = [
                {
                    "number": 1,
                    "state": "open",
                    "head_repo": "owner/repo",
                    "visibility": "public",
                    "head_sha": SHA_1,
                    "gh_updated_at": "2026-12-31T03:00:00Z",
                },
                {
                    "number": 2,
                    "state": "open",
                    "head_repo": "owner/repo",
                    "visibility": "public",
                    "head_sha": SHA_2,
                    "gh_updated_at": "2026-12-31T02:00:00Z",
                },
                {
                    "number": 3,
                    "state": "open",
                    "head_repo": "owner/repo",
                    "visibility": "public",
                    "head_sha": SHA_3,
                    "gh_updated_at": "2026-12-31T01:00:00Z",
                },
            ]
            summary = fetch_pr_metadata.fetch_and_export_pr_metadata(
                repo="owner/repo",
                pulls=pulls,
                output_dir=out_dir,
                api_base=srv.base_url,
                max_prs=10,
                max_pages_per_resource=1,
                min_rate_remaining=100,
            )
            self.assertTrue(summary["rate_limit_stopped"])
            self.assertEqual(summary["exported_numbers"], [1, 2])
            self.assertEqual(summary["complete_numbers"], [])
            self.assertEqual(summary["partial_numbers"], [1, 2])
            self.assertFalse(
                (out_dir / "owner" / "repo" / "pulls-meta" / "3.json").exists()
            )
            for n in (1, 2):
                m = json.loads(
                    (out_dir / "owner" / "repo" / "pulls-meta" / f"{n}.json").read_text(
                        encoding="utf-8"
                    )
                )
                self.assertEqual(m["completeness"], "partial")

    def test_repositories_id_link_pagination_and_rejected_evil_link_honesty(self):
        # Oracle (BLOCKING-1): live GitHub Link rel="next" uses /repositories/<repo_id>/...
        # which MUST be followed to yield completeness="complete"; evil external or
        # wrong-repo-id rel="next" MUST NOT be fetched AND MUST mark completeness="partial".
        evil_hits: list[str] = []
        evil_srv = MockGitHubServer(lambda p, _h: evil_hits.append(p) or (200, {}, []))
        self.addCleanup(evil_srv.close)

        srv_ref: dict[str, MockGitHubServer] = {}

        def respond(path, _headers):
            base = srv_ref["srv"].base_url
            hdrs = {"X-RateLimit-Remaining": "900"}
            if path == "/repos/owner/repo":
                return (
                    200,
                    hdrs,
                    {"id": 627308783, "private": False, "visibility": "public"},
                )
            # PR #1: live GitHub /repositories/627308783/... multi-page pagination
            if path == "/repos/owner/repo/issues/1/comments?per_page=100":
                return (
                    200,
                    {
                        **hdrs,
                        "Link": f'<{base}/repositories/627308783/issues/1/comments?per_page=100&page=2>; rel="next"',
                    },
                    [{"id": 101, "body": "page1", "user": {"login": "a"}}],
                )
            if path == "/repositories/627308783/issues/1/comments?per_page=100&page=2":
                return 200, hdrs, [{"id": 102, "body": "page2", "user": {"login": "b"}}]
            if path.startswith("/repos/owner/repo/pulls/1/"):
                return 200, hdrs, []
            if path.startswith(f"/repos/owner/repo/commits/{SHA_1}/check-runs"):
                return (
                    200,
                    {
                        **hdrs,
                        "Link": f'<{base}/repositories/627308783/commits/{SHA_1}/check-runs?per_page=100&page=2>; rel="next"',
                    },
                    {"check_runs": [{"id": 1, "name": "c1", "head_sha": SHA_1}]},
                )
            if (
                path
                == f"/repositories/627308783/commits/{SHA_1}/check-runs?per_page=100&page=2"
            ):
                return (
                    200,
                    hdrs,
                    {"check_runs": [{"id": 2, "name": "c2", "head_sha": SHA_1}]},
                )
            if path.startswith(f"/repos/owner/repo/commits/{SHA_1}/status"):
                return 200, hdrs, {"sha": SHA_1, "statuses": []}
            # PR #2: evil cross-origin Link rel="next" -> refused AND partial!
            if path == "/repos/owner/repo/issues/2/comments?per_page=100":
                return (
                    200,
                    {
                        **hdrs,
                        "Link": f'<{evil_srv.base_url}/steal?page=2>; rel="next"',
                    },
                    [{"id": 201, "body": "only-p1", "user": {"login": "a"}}],
                )
            if path.startswith("/repos/owner/repo/pulls/2/"):
                return 200, hdrs, []
            if path.startswith(f"/repos/owner/repo/commits/{SHA_2}/check-runs"):
                return 200, hdrs, {"check_runs": []}
            if path.startswith(f"/repos/owner/repo/commits/{SHA_2}/status"):
                return 200, hdrs, {"sha": SHA_2, "statuses": []}
            # PR #3: wrong numeric repo_id in Link rel="next" -> refused AND partial!
            if path == "/repos/owner/repo/issues/3/comments?per_page=100":
                return (
                    200,
                    {
                        **hdrs,
                        "Link": f'<{base}/repositories/999999/issues/3/comments?per_page=100&page=2>; rel="next"',
                    },
                    [{"id": 301, "body": "p1", "user": {"login": "a"}}],
                )
            if path.startswith("/repos/owner/repo/pulls/3/"):
                return 200, hdrs, []
            if path.startswith(f"/repos/owner/repo/commits/{SHA_3}/check-runs"):
                return 200, hdrs, {"check_runs": []}
            if path.startswith(f"/repos/owner/repo/commits/{SHA_3}/status"):
                return 200, hdrs, {"sha": SHA_3, "statuses": []}
            return 404, hdrs, {"message": "not found"}

        srv = MockGitHubServer(respond)
        srv_ref["srv"] = srv
        self.addCleanup(srv.close)

        with tempfile.TemporaryDirectory() as tmp:
            out_dir = Path(tmp) / "out"
            summary = fetch_pr_metadata.fetch_and_export_pr_metadata(
                repo="owner/repo",
                pulls=[
                    {
                        "number": 1,
                        "state": "open",
                        "head_repo": "owner/repo",
                        "visibility": "public",
                        "head_sha": SHA_1,
                        "gh_updated_at": "2026-12-31T03:00:00Z",
                    },
                    {
                        "number": 2,
                        "state": "open",
                        "head_repo": "owner/repo",
                        "visibility": "public",
                        "head_sha": SHA_2,
                        "gh_updated_at": "2026-12-31T02:00:00Z",
                    },
                    {
                        "number": 3,
                        "state": "open",
                        "head_repo": "owner/repo",
                        "visibility": "public",
                        "head_sha": SHA_3,
                        "gh_updated_at": "2026-12-31T01:00:00Z",
                    },
                ],
                output_dir=out_dir,
                api_base=srv.base_url,
                max_prs=10,
                max_pages_per_resource=5,
            )
            self.assertEqual(evil_hits, [])
            self.assertFalse(any("/repositories/999999/" in p for p in srv.requests))
            self.assertEqual(summary["complete_numbers"], [1])
            self.assertEqual(summary["partial_numbers"], [2, 3])
            m1 = json.loads(
                (out_dir / "owner" / "repo" / "pulls-meta" / "1.json").read_text(
                    encoding="utf-8"
                )
            )
            self.assertEqual(m1["completeness"], "complete")
            self.assertEqual([c["id"] for c in m1["comments"]], [101, 102])
            self.assertEqual(len(m1["checks"]), 2)
            for n in (2, 3):
                mn = json.loads(
                    (out_dir / "owner" / "repo" / "pulls-meta" / f"{n}.json").read_text(
                        encoding="utf-8"
                    )
                )
                self.assertEqual(mn["completeness"], "partial")

    def test_deleted_fork_and_missing_head_repo_fail_closed(self):
        # Oracle (BLOCKING-2): deleted forks (head_repo=None or head.repo=None),
        # missing head_repo, unknown/missing visibility, or private base.repo MUST
        # fail closed without making PR endpoint requests.
        def respond(path, _headers):
            if path == "/repos/owner/repo":
                return (
                    200,
                    {"X-RateLimit-Remaining": "900"},
                    {"id": 123, "private": False, "visibility": "public"},
                )
            raise AssertionError(
                f"must not fetch PR endpoint for non-public/deleted-fork PR: {path}"
            )

        srv = MockGitHubServer(respond)
        self.addCleanup(srv.close)

        with tempfile.TemporaryDirectory() as tmp:
            out_dir = Path(tmp) / "out"
            pulls = [
                {
                    "number": 101,
                    "head_repo": None,
                    "is_fork": True,
                    "visibility": "public",
                    "head_sha": SHA_1,
                },
                {
                    "number": 102,
                    "head_repo": None,
                    "is_fork": True,
                    "visibility": "unknown",
                    "head_sha": SHA_1,
                },
                {
                    "number": 103,
                    "head_repo": "",
                    "is_fork": False,
                    "visibility": "public",
                    "head_sha": SHA_1,
                },
                {
                    "number": 104,
                    "is_fork": False,
                    "visibility": "public",
                    "head_sha": SHA_1,
                },
                {
                    "number": 105,
                    "head": {"repo": None, "sha": SHA_1},
                    "visibility": "public",
                },
                {
                    "number": 106,
                    "head_repo": "owner/repo",
                    "head_sha": SHA_1,
                },  # missing visibility
                {
                    "number": 107,
                    "head_repo": "owner/repo",
                    "visibility": "public",
                    "base": {"repo": {"private": True}},
                    "head_sha": SHA_1,
                },
            ]
            summary = fetch_pr_metadata.fetch_and_export_pr_metadata(
                repo="owner/repo",
                pulls=pulls,
                output_dir=out_dir,
                api_base=srv.base_url,
            )
            self.assertEqual(summary["exported_count"], 0)
            self.assertEqual(
                summary["skipped_non_public_numbers"],
                [101, 102, 103, 104, 105, 106, 107],
            )
            self.assertEqual(srv.requests, ["/repos/owner/repo"])

    def test_all_endpoint_outage_404_and_500_skips_export_and_records_failed_pr_numbers(
        self,
    ):
        # Oracle (BLOCKING-5): when 0 of 5 endpoints succeed (all-404 deleted PR
        # or all-500 server outage), NEVER write an empty "partial" manifest;
        # record the PR number in summary["failed_pr_numbers"].
        def respond(path, _headers):
            hdrs = {"X-RateLimit-Remaining": "900"}
            if path == "/repos/owner/repo":
                return 200, hdrs, {"id": 42, "private": False, "visibility": "public"}
            if "/issues/10/" in path or "/pulls/10/" in path or SHA_1 in path:
                return 404, hdrs, {"message": "Not Found"}
            if "/issues/11/" in path or "/pulls/11/" in path or SHA_2 in path:
                return 500, hdrs, {"message": "Internal Server Error"}
            return 200, hdrs, []

        srv = MockGitHubServer(respond)
        self.addCleanup(srv.close)

        with tempfile.TemporaryDirectory() as tmp:
            out_dir = Path(tmp) / "out"
            summary = fetch_pr_metadata.fetch_and_export_pr_metadata(
                repo="owner/repo",
                pulls=[
                    {
                        "number": 10,
                        "state": "open",
                        "head_repo": "owner/repo",
                        "visibility": "public",
                        "head_sha": SHA_1,
                        "gh_updated_at": "2026-12-31T02:00:00Z",
                    },
                    {
                        "number": 11,
                        "state": "open",
                        "head_repo": "owner/repo",
                        "visibility": "public",
                        "head_sha": SHA_2,
                        "gh_updated_at": "2026-12-31T01:00:00Z",
                    },
                ],
                output_dir=out_dir,
                api_base=srv.base_url,
            )
            self.assertEqual(summary["exported_numbers"], [])
            self.assertEqual(summary["partial_numbers"], [])
            self.assertEqual(summary["complete_numbers"], [])
            self.assertEqual(summary["failed_pr_numbers"], [10, 11])
            self.assertFalse(
                (out_dir / "owner" / "repo" / "pulls-meta" / "10.json").exists()
            )
            self.assertFalse(
                (out_dir / "owner" / "repo" / "pulls-meta" / "11.json").exists()
            )

    def test_cross_origin_302_redirect_refused_and_never_leaks_bearer_token(self):
        # Oracle (BLOCKING-6): cross-origin HTTP 302 redirect MUST be refused
        # without contacting the external host (0 requests, 0 Authorization leaks),
        # and same-origin 302 redirects strip Authorization via add_unredirected_header.
        evil_hits: list[tuple[str, str | None]] = []

        def evil_respond(path, headers):
            evil_hits.append((path, headers.get("Authorization")))
            return 200, {}, {"private": False, "visibility": "public"}

        evil_srv = MockGitHubServer(evil_respond)
        self.addCleanup(evil_srv.close)

        same_origin_auths: list[tuple[str, str | None]] = []
        srv_ref: dict[str, MockGitHubServer] = {}

        def api_respond(path, headers):
            same_origin_auths.append((path, headers.get("Authorization")))
            if path == "/repos/owner/evil-redirect":
                return 302, {"Location": f"{evil_srv.base_url}/steal"}, {}
            if path == "/repos/owner/same-origin-redirect":
                return (
                    302,
                    {"Location": f"{srv_ref['srv'].base_url}/repos/owner/final"},
                    {},
                )
            if path == "/repos/owner/final":
                return (
                    200,
                    {"X-RateLimit-Remaining": "900"},
                    {"private": False, "visibility": "public"},
                )
            return 404, {}, {}

        api_srv = MockGitHubServer(api_respond)
        srv_ref["srv"] = api_srv
        self.addCleanup(api_srv.close)

        client = fetch_pr_metadata.GitHubRestClient(
            api_base=api_srv.base_url, token="SUPER_SECRET_BEARER"
        )
        with self.assertRaises(fetch_pr_metadata.urllib.error.HTTPError):
            client.get_json(f"{api_srv.base_url}/repos/owner/evil-redirect")
        self.assertEqual(evil_hits, [])

        # Same-origin redirect succeeds WITHOUT forwarding Authorization!
        data, _link = client.get_json(
            f"{api_srv.base_url}/repos/owner/same-origin-redirect"
        )
        self.assertEqual(data["visibility"], "public")
        self.assertEqual(
            same_origin_auths[-2:],
            [
                ("/repos/owner/same-origin-redirect", "Bearer SUPER_SECRET_BEARER"),
                ("/repos/owner/final", None),
            ],
        )

    def test_non_rate_limit_403_retries_unauth_for_public_and_fails_closed_for_private(
        self,
    ):
        # Oracle (Reviewer Rec #1): authenticated non-rate-limit 403 (e.g. github.token
        # with checks: none hitting /check-runs) retries ONCE without Authorization
        # preserving authenticated rate_limit_remaining; rate-limit 403 (remaining=0)
        # does NOT retry; private repo 403->404 fails closed.
        def respond(path, headers):
            has_auth = bool(headers.get("Authorization"))
            if path == "/repos/owner/public-repo":
                return (
                    200,
                    {"X-RateLimit-Remaining": "900"},
                    {"id": 55, "private": False, "visibility": "public"},
                )
            if path.startswith("/repos/owner/public-repo/issues/") or path.startswith(
                "/repos/owner/public-repo/pulls/"
            ):
                return 200, {"X-RateLimit-Remaining": "895"}, []
            if path.startswith(f"/repos/owner/public-repo/commits/{SHA_1}/check-runs"):
                if has_auth:
                    return (
                        403,
                        {"X-RateLimit-Remaining": "894"},
                        {"message": "Resource not accessible by integration"},
                    )
                return (
                    200,
                    {"X-RateLimit-Remaining": "58"},
                    {"check_runs": [{"id": 9, "name": "ci", "head_sha": SHA_1}]},
                )
            if path.startswith(f"/repos/owner/public-repo/commits/{SHA_1}/status"):
                return (
                    200,
                    {"X-RateLimit-Remaining": "893"},
                    {"sha": SHA_1, "statuses": []},
                )
            if path == "/repos/owner/rate-limited":
                return (
                    403,
                    {"X-RateLimit-Remaining": "0"},
                    {"message": "API rate limit exceeded"},
                )
            if path == "/repos/owner/private-repo":
                if has_auth:
                    return (
                        403,
                        {"X-RateLimit-Remaining": "890"},
                        {"message": "Forbidden"},
                    )
                return 404, {"X-RateLimit-Remaining": "57"}, {"message": "Not Found"}
            return 404, {}, {}

        srv = MockGitHubServer(respond)
        self.addCleanup(srv.close)

        with tempfile.TemporaryDirectory() as tmp:
            out_dir = Path(tmp) / "out"
            summary = fetch_pr_metadata.fetch_and_export_pr_metadata(
                repo="owner/public-repo",
                pulls=[
                    {
                        "number": 1,
                        "state": "open",
                        "head_repo": "owner/public-repo",
                        "visibility": "public",
                        "head_sha": SHA_1,
                    },
                ],
                output_dir=out_dir,
                api_base=srv.base_url,
                token="ghs_limited_token",
                min_rate_remaining=100,
            )
            self.assertEqual(summary["complete_numbers"], [1])
            self.assertFalse(summary["rate_limit_stopped"])
            # Authenticated rate limit preserved (NOT overwritten by unauth 58!)
            self.assertEqual(summary["rate_limit_remaining"], 893)
            m1 = json.loads(
                (out_dir / "owner" / "public-repo" / "pulls-meta" / "1.json").read_text(
                    encoding="utf-8"
                )
            )
            self.assertEqual(m1["completeness"], "complete")
            self.assertEqual(len(m1["checks"]), 1)

        # Rate-limit 403 (remaining=0) must NOT retry unauthenticated
        srv.requests.clear()
        client_rl = fetch_pr_metadata.GitHubRestClient(
            api_base=srv.base_url, token="ghs_tok"
        )
        with self.assertRaises(fetch_pr_metadata.urllib.error.HTTPError) as ctx_rl:
            client_rl.get_json(f"{srv.base_url}/repos/owner/rate-limited")
        self.assertEqual(ctx_rl.exception.code, 403)
        self.assertEqual(srv.requests, ["/repos/owner/rate-limited"])

        # Private repo 403 -> unauth 404 fails closed
        srv.requests.clear()
        client_priv = fetch_pr_metadata.GitHubRestClient(
            api_base=srv.base_url, token="ghs_tok"
        )
        with self.assertRaises(fetch_pr_metadata.urllib.error.HTTPError) as ctx_priv:
            client_priv.get_json(f"{srv.base_url}/repos/owner/private-repo")
        self.assertEqual(ctx_priv.exception.code, 404)


if __name__ == "__main__":
    unittest.main()
