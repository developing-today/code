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
                    {"full_name": "owner/secret", "private": True, "visibility": "private"},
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
                            "body": "See logs https://pipelines.actions.githubusercontent.com/abc?sig=secret123 and https://github.com/owner/repo/issues/1",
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
                                "visibility": "public",
                                "head_sha": SHA_2,
                                "gh_updated_at": "2026-12-31T09:00:00Z",
                            },
                            # Open PR (newest open -> #1 selected)
                            {
                                "number": 20,
                                "state": "open",
                                "visibility": "public",
                                "head_sha": SHA_1,
                                "gh_updated_at": "2026-12-30T08:00:00Z",
                            },
                            # Older closed PR (excluded by --max-prs=2)
                            {
                                "number": 5,
                                "state": "closed",
                                "visibility": "public",
                                "head_sha": SHA_3,
                                "gh_updated_at": "2026-12-01T00:00:00Z",
                            },
                            # Private fork PR (must be skipped & recorded)
                            {
                                "number": 99,
                                "state": "open",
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
            self.assertIn("https://github.com/owner/repo/issues/1", manifest20["comments"][0]["body"])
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
                return 200, {"X-RateLimit-Remaining": "500"}, {"private": False, "visibility": "public"}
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
                return 200, {"X-RateLimit-Remaining": "400"}, {"sha": SHA_1, "statuses": []}
            # PR #2: check-runs returns HTTP 403 -> partial, AND rate limit drops below 100!
            if path.startswith("/repos/owner/repo/issues/2/") or path.startswith("/repos/owner/repo/pulls/2/"):
                return 200, {"X-RateLimit-Remaining": "200"}, []
            if path.startswith(f"/repos/owner/repo/commits/{SHA_2}/check-runs"):
                return 403, {"X-RateLimit-Remaining": "50"}, {"message": "forbidden"}
            if path.startswith(f"/repos/owner/repo/commits/{SHA_2}/status"):
                return 200, {"X-RateLimit-Remaining": "50"}, {"sha": SHA_2, "statuses": []}
            raise AssertionError(f"PR #3 must not be fetched after rate limit dropped: {path}")

        srv = MockGitHubServer(respond)
        srv_ref["srv"] = srv
        self.addCleanup(srv.close)

        with tempfile.TemporaryDirectory() as tmp:
            out_dir = Path(tmp) / "out"
            pulls = [
                {"number": 1, "state": "open", "visibility": "public", "head_sha": SHA_1, "gh_updated_at": "2026-12-31T03:00:00Z"},
                {"number": 2, "state": "open", "visibility": "public", "head_sha": SHA_2, "gh_updated_at": "2026-12-31T02:00:00Z"},
                {"number": 3, "state": "open", "visibility": "public", "head_sha": SHA_3, "gh_updated_at": "2026-12-31T01:00:00Z"},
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
            self.assertFalse((out_dir / "owner" / "repo" / "pulls-meta" / "3.json").exists())
            for n in (1, 2):
                m = json.loads(
                    (out_dir / "owner" / "repo" / "pulls-meta" / f"{n}.json").read_text(
                        encoding="utf-8"
                    )
                )
                self.assertEqual(m["completeness"], "partial")


if __name__ == "__main__":
    unittest.main()
