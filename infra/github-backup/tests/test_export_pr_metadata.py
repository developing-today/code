#!/usr/bin/env python3
"""Unit, property, and strict CLI tests for export_pr_metadata.py (#32402, #3352).

Oracles:
- Strict #3352 CLI contract: every unknown flag, stray positional, valueless
  option, invalid boolean=val, or invalid option value exits with status 2
  before touching disk; `--opt=value` matches `--opt value`; `--dry-run`
  writes zero files.
- Public-only fail-closed invariant (#32402): non-public repos (repo-level
  visibility != "public" or private=True) and non-public/private-fork PRs
  NEVER write manifests under `<output-dir>/<owner>/<repo>/pulls-meta/`.
- Normalization & integrity: deleted comments/reviews always clear `body` to
  None with `deleted=True`; checks with mismatched or malformed `head_sha`
  are dropped; check summaries are clamped to MAX_SUMMARY_LEN (4096);
  atomic output matches `infra/github-backup/rehost/worker/src/api.js` schema.

Run: python3 infra/github-backup/tests/test_export_pr_metadata.py
"""

from __future__ import annotations

import io
import json
import os
import random
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path

BIN = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "bin"))
sys.path.insert(0, BIN)

import export_pr_metadata

SHA_A = "a" * 40
SHA_B = "b" * 40


class ExportPrMetadataTests(unittest.TestCase):
    def test_strict_cli_rejects_bad_arguments_with_exit_2_before_io(self):
        # Oracle (#3352): unaccounted/invalid CLI args exit 2 with zero disk side effects.
        with tempfile.TemporaryDirectory() as tmp:
            out_dir = Path(tmp) / "must-not-exist"
            cases = [
                ["--unknown"],
                ["stray-positional"],
                ["--repo"],
                ["--repo", "--dry-run"],
                ["--repo=", "--input-json", "x.json", "--dry-run"],
                ["--repo", "", "--input-json", "x.json", "--dry-run"],
                ["--repo", "o/r", "--input-json", "", "--dry-run"],
                [
                    "--repo",
                    "o/r",
                    "--input-json",
                    "x.json",
                    "--dry-run",
                    "--source-provenance",
                    "",
                ],
                ["--dry-run=true", "--repo", "o/r", "--input-json", "x.json"],
                ["--repo", "bad-repo", "--input-json", "x.json", "--dry-run"],
                ["--repo", "../evil", "--input-json", "x.json", "--dry-run"],
                ["--repo", "o/r", "--dry-run"],  # missing --input-json
                ["--repo", "o/r", "--input-json", "x.json"],  # missing --output-dir
                [
                    "--repo",
                    "o/r",
                    "--input-json",
                    "x.json",
                    "--dry-run",
                    "--number",
                    "0",
                ],
                [
                    "--repo",
                    "o/r",
                    "--input-json",
                    "x.json",
                    "--dry-run",
                    "--visibility",
                    "secret",
                ],
                [
                    "--repo",
                    "o/r",
                    "--input-json",
                    "x.json",
                    "--dry-run",
                    "--completeness",
                    "half",
                ],
                [
                    "--repo",
                    "o/r",
                    "--input-json",
                    "x.json",
                    "--dry-run",
                    "--stale-after-seconds",
                    "-1",
                ],
                [
                    "--repo",
                    "o/r",
                    "--input-json",
                    "x.json",
                    "--dry-run",
                    "--generated-at",
                    "not-a-timestamp",
                ],
            ]
            for argv in cases:
                with self.subTest(argv=argv):
                    err = io.StringIO()
                    with redirect_stderr(err):
                        rc = export_pr_metadata.main(argv)
                    self.assertEqual(rc, 2)
                    self.assertFalse(out_dir.exists())

    def test_help_flag_exits_0_and_prints_contract(self):
        # Oracle (#3352): --help/-h exits 0 and documents CLI options.
        for flag in ("--help", "-h"):
            out = io.StringIO()
            with redirect_stdout(out):
                rc = export_pr_metadata.main([flag])
            self.assertEqual(rc, 0)
            self.assertIn("--input-json", out.getvalue())

    def test_opt_equals_value_and_dry_run_writes_no_files(self):
        # Oracle (#3352): --opt=value parses identically to --opt value and --dry-run writes nothing.
        with tempfile.TemporaryDirectory() as tmp:
            snap = Path(tmp) / "snap.json"
            out_dir = Path(tmp) / "out"
            snap.write_text(
                json.dumps(
                    {
                        "visibility": "public",
                        "pulls": [
                            {
                                "number": 42,
                                "head_sha": SHA_A,
                                "comments": [],
                                "reviews": [],
                                "checks": [],
                            }
                        ],
                    }
                ),
                encoding="utf-8",
            )
            out = io.StringIO()
            with redirect_stdout(out):
                rc = export_pr_metadata.main(
                    [
                        "--repo=owner/repo",
                        f"--input-json={snap}",
                        f"--output-dir={out_dir}",
                        "--stale-after-seconds=1800",
                        "--generated-at=2026-12-31T12:00:00Z",
                        "--dry-run",
                    ]
                )
            self.assertEqual(rc, 0)
            summary = json.loads(out.getvalue())
            self.assertTrue(summary["dry_run"])
            self.assertEqual(summary["exported_numbers"], [42])
            self.assertFalse(out_dir.exists())

    def test_public_only_fail_closed_for_private_repo_and_private_forks(self):
        # Oracle (#32402): repo-level non-public visibility blocks ALL PRs (even
        # if a PR claims visibility=public), and PR-level private/fork flags skip export.
        with tempfile.TemporaryDirectory() as tmp:
            out_dir = Path(tmp) / "out"
            # Private repo cannot be overridden by PR-level visibility="public"
            priv_summary = export_pr_metadata.export_pr_metadata(
                repo="owner/secret",
                snapshot={
                    "private": True,
                    "pulls": [
                        {"number": 1, "visibility": "public", "head_sha": SHA_A},
                        {"number": 2, "head_sha": SHA_A},
                    ],
                },
                output_dir=out_dir,
            )
            self.assertEqual(priv_summary["exported_count"], 0)
            self.assertEqual(priv_summary["skipped_non_public_numbers"], [1, 2])
            self.assertFalse((out_dir / "owner" / "secret").exists())

            # Public repo with mixed public/private/private-fork PRs
            mixed_summary = export_pr_metadata.export_pr_metadata(
                repo="owner/repo",
                snapshot={
                    "visibility": "public",
                    "pulls": [
                        {"number": 10, "head_sha": SHA_A},
                        {"number": 11, "private": True, "head_sha": SHA_A},
                        {"number": 12, "head_repo_private": True, "head_sha": SHA_A},
                        {"number": 13, "is_private_fork": True, "head_sha": SHA_A},
                        {"number": 14, "visibility": "internal", "head_sha": SHA_A},
                    ],
                },
                output_dir=out_dir,
            )
            self.assertEqual(mixed_summary["exported_numbers"], [10])
            self.assertEqual(
                mixed_summary["skipped_non_public_numbers"], [11, 12, 13, 14]
            )
            self.assertTrue(
                (out_dir / "owner" / "repo" / "pulls-meta" / "10.json").is_file()
            )
            for n in (11, 12, 13, 14):
                self.assertFalse(
                    (out_dir / "owner" / "repo" / "pulls-meta" / f"{n}.json").exists()
                )

    def test_normalization_deletions_review_threads_and_head_sha_check_binding(self):
        # Oracle: api.js manifest schema — deleted items clear body, review comments
        # preserve path/line/side/thread fields, checks with wrong head_sha are dropped,
        # and summary > 4096 chars is clamped.
        with tempfile.TemporaryDirectory() as tmp:
            out_dir = Path(tmp) / "out"
            long_summary = "x" * 5000
            summary = export_pr_metadata.export_pr_metadata(
                repo="developing-today/code",
                snapshot={
                    "visibility": "public",
                    "pulls": [
                        {
                            "number": 99,
                            "head_sha": SHA_A.upper(),
                            "completeness": "complete",
                            "comments": [
                                {
                                    "id": 1,
                                    "kind": "issue",
                                    "body": "edited comment",
                                    "author": "alice",
                                    "created_at": "2026-12-30T01:00:00Z",
                                    "updated_at": "2026-12-30T02:00:00Z",
                                },
                                {
                                    "id": 2,
                                    "kind": "issue",
                                    "body": "must be wiped",
                                    "author": "bob",
                                    "deleted": True,
                                    "deleted_at": "2026-12-30T03:00:00Z",
                                },
                                {
                                    "id": 3,
                                    "kind": "review",
                                    "body": "inline nit",
                                    "author": "carol",
                                    "path": "src/main.rs",
                                    "line": 42,
                                    "side": "RIGHT",
                                    "commit_id": SHA_A,
                                    "in_reply_to_id": 100,
                                    "thread_id": 100,
                                    "thread_resolved": True,
                                },
                            ],
                            "reviews": [
                                {
                                    "id": 10,
                                    "state": "approved",
                                    "body": "lgtm",
                                    "author": "dave",
                                    "submitted_at": "2026-12-30T04:00:00Z",
                                },
                                {
                                    "id": 11,
                                    "state": "commented",
                                    "body": "secret deleted review",
                                    "deleted_at": "2026-12-30T05:00:00Z",
                                },
                            ],
                            "checks": [
                                {
                                    "id": "cr-1",
                                    "source": "check_run",
                                    "name": "ci",
                                    "status": "completed",
                                    "conclusion": "success",
                                    "summary": long_summary,
                                    "head_sha": SHA_A,
                                },
                                {
                                    "id": "cr-stale",
                                    "source": "check_run",
                                    "name": "old-sha",
                                    "head_sha": SHA_B,
                                },
                                {
                                    "id": "cr-badsha",
                                    "source": "check_run",
                                    "name": "bad-sha",
                                    "head_sha": "not-hex!",
                                },
                            ],
                        }
                    ],
                },
                output_dir=out_dir,
                generated_at="2026-12-31T10:00:00Z",
            )
            self.assertEqual(summary["exported_numbers"], [99])
            dest = out_dir / "developing-today" / "code" / "pulls-meta" / "99.json"
            doc = json.loads(dest.read_text(encoding="utf-8"))
            self.assertEqual(doc["version"], 1)
            self.assertEqual(doc["visibility"], "public")
            self.assertEqual(doc["head_sha"], SHA_A)
            self.assertEqual(doc["completeness"], "complete")
            self.assertTrue(doc["comments"][0]["edited"])
            self.assertTrue(doc["comments"][1]["deleted"])
            self.assertIsNone(doc["comments"][1]["body"])
            self.assertEqual(doc["comments"][2]["path"], "src/main.rs")
            self.assertEqual(doc["comments"][2]["line"], 42)
            self.assertEqual(doc["comments"][2]["thread_id"], "100")
            self.assertTrue(doc["comments"][2]["thread_resolved"])
            self.assertEqual(doc["reviews"][0]["state"], "APPROVED")
            self.assertTrue(doc["reviews"][1]["deleted"])
            self.assertIsNone(doc["reviews"][1]["body"])
            self.assertEqual(len(doc["checks"]), 1)
            self.assertEqual(doc["checks"][0]["id"], "cr-1")
            self.assertEqual(
                len(doc["checks"][0]["summary"]), export_pr_metadata.MAX_SUMMARY_LEN
            )

    def test_property_privacy_deletion_and_head_sha_invariants(self):
        # Oracle (PBT): across 200 randomized PR records, non-public records NEVER
        # export, deleted comments/reviews ALWAYS have body=None, and every exported
        # check matches the PR's exact head_sha.
        rng = random.Random(32402)
        with tempfile.TemporaryDirectory() as tmp:
            out_dir = Path(tmp) / "out"
            for i in range(1, 201):
                repo_vis = rng.choice(["public", "private", "internal", None])
                pr_vis = rng.choice(["public", "private", "internal", None])
                pr_priv = rng.choice([True, False, None])
                head_priv = rng.choice([True, False, None])
                priv_fork = rng.choice([True, False, None])
                pr_sha = f"{i:040x}"
                other_sha = f"{(i + 1000):040x}"

                pr_doc = {
                    "number": i,
                    "head_sha": pr_sha,
                    "comments": [
                        {
                            "id": 1,
                            "body": "secret",
                            "deleted": rng.choice([True, False]),
                        }
                    ],
                    "reviews": [
                        {
                            "id": 2,
                            "body": "rev",
                            "deleted": rng.choice([True, False]),
                        }
                    ],
                    "checks": [
                        {"id": "ok", "head_sha": pr_sha},
                        {"id": "mismatch", "head_sha": other_sha},
                    ],
                }
                if pr_vis is not None:
                    pr_doc["visibility"] = pr_vis
                if pr_priv is not None:
                    pr_doc["private"] = pr_priv
                if head_priv is not None:
                    pr_doc["head_repo_private"] = head_priv
                if priv_fork is not None:
                    pr_doc["is_private_fork"] = priv_fork

                snap = {"pulls": [pr_doc]}
                if repo_vis is not None:
                    snap["visibility"] = repo_vis

                summary = export_pr_metadata.export_pr_metadata(
                    repo="owner/pbt",
                    snapshot=snap,
                    output_dir=out_dir,
                )
                effective_vis = pr_vis if pr_vis is not None else repo_vis
                expected_public = (
                    (repo_vis is None or repo_vis == "public")
                    and effective_vis == "public"
                    and pr_priv is not True
                    and head_priv is not True
                    and priv_fork is not True
                )
                dest = out_dir / "owner" / "pbt" / "pulls-meta" / f"{i}.json"
                if not expected_public:
                    self.assertEqual(summary["exported_count"], 0)
                    self.assertFalse(dest.exists())
                else:
                    self.assertEqual(summary["exported_numbers"], [i])
                    doc = json.loads(dest.read_text(encoding="utf-8"))
                    for c in doc["comments"]:
                        if c["deleted"]:
                            self.assertIsNone(c["body"])
                    for r in doc["reviews"]:
                        if r["deleted"]:
                            self.assertIsNone(r["body"])
                    for chk in doc["checks"]:
                        self.assertEqual(chk["head_sha"], pr_sha)

    def test_contradictory_private_true_with_visibility_public_fails_closed(self):
        # Oracle (#32402 / Reviewer B1): private: True ALWAYS wins over
        # visibility: "public" (both on snapshot and CLI override), exporting 0 manifests.
        with tempfile.TemporaryDirectory() as tmp:
            out_dir = Path(tmp) / "out"
            for vis_override in (None, "public"):
                with self.subTest(vis_override=vis_override):
                    summary = export_pr_metadata.export_pr_metadata(
                        repo="owner/secret",
                        snapshot={
                            "private": True,
                            "visibility": "public",
                            "pulls": [
                                {"number": 1, "visibility": "public", "head_sha": SHA_A}
                            ],
                        },
                        output_dir=out_dir,
                        visibility=vis_override,
                    )
                    self.assertEqual(summary["exported_count"], 0)
                    self.assertEqual(summary["skipped_non_public_numbers"], [1])
                    self.assertFalse((out_dir / "owner" / "secret").exists())

    def test_direct_export_sanitizes_signed_urls_actions_hosts_backticks_and_emails(
        self,
    ):
        # Oracle (#32402 / Reviewer B1 + Challenger BLOCKING-4): standalone
        # export_pr_metadata redacts signed URLs, *.actions.githubusercontent.com,
        # backtick/brace-wrapped forbidden hosts, mailto:, and raw emails while
        # preserving safe GitHub URLs and non-email @version pins.
        with tempfile.TemporaryDirectory() as tmp:
            out_dir = Path(tmp) / "out"
            summary = export_pr_metadata.export_pr_metadata(
                repo="owner/repo",
                snapshot={
                    "visibility": "public",
                    "pulls": [
                        {
                            "number": 7,
                            "head_sha": SHA_A,
                            "comments": [
                                {
                                    "id": 10,
                                    "kind": "issue",
                                    "body": (
                                        "See https://s3.amazonaws.com/x?X-Amz-Signature=leak1 "
                                        "and `https://objects.githubusercontent.com` "
                                        "and {https://pipelinesghubeus23.actions.githubusercontent.com/log} "
                                        "and https://results-receiver.actions.githubusercontent.com/r "
                                        "contact alice.secret@corp.internal or mailto:bob@private.org. "
                                        "Keep https://github.com/owner/repo/pull/7 and actions/checkout@v4.1.0."
                                    ),
                                    "html_url": "https://pipelinesghubeus23.actions.githubusercontent.com/bad",
                                }
                            ],
                            "reviews": [
                                {
                                    "id": 20,
                                    "state": "COMMENTED",
                                    "body": "Email dev@internal.corp or https://example.com/a?sig=topsecret",
                                    "html_url": "https://example.com/r?token=leakedtok",
                                }
                            ],
                            "checks": [
                                {
                                    "id": "c-1",
                                    "source": "check_run",
                                    "name": "ci",
                                    "head_sha": SHA_A,
                                    "summary": "Logs at https://github.com/owner/repo/actions/runs/5/logs by ops@corp.internal",
                                    "details_url": "https://pipelines.actions.githubusercontent.com/abc",
                                }
                            ],
                        }
                    ],
                },
                output_dir=out_dir,
            )
            self.assertEqual(summary["exported_numbers"], [7])
            dest = out_dir / "owner" / "repo" / "pulls-meta" / "7.json"
            doc = json.loads(dest.read_text(encoding="utf-8"))
            raw = json.dumps(doc)
            for forbidden in (
                "leak1",
                "objects.githubusercontent.com",
                "pipelinesghubeus23.actions.githubusercontent.com",
                "results-receiver.actions.githubusercontent.com",
                "alice.secret@corp.internal",
                "bob@private.org",
                "dev@internal.corp",
                "topsecret",
                "leakedtok",
                "ops@corp.internal",
                "pipelines.actions.githubusercontent.com",
                "/actions/runs/5/logs",
            ):
                self.assertNotIn(forbidden, raw)
            self.assertIn(
                "https://github.com/owner/repo/pull/7", doc["comments"][0]["body"]
            )
            self.assertIn("actions/checkout@v4.1.0", doc["comments"][0]["body"])
            self.assertIn("`[redacted-url]`", doc["comments"][0]["body"])
            self.assertIn("[redacted-email]", doc["comments"][0]["body"])
            self.assertIsNone(doc["comments"][0]["html_url"])
            self.assertIsNone(doc["reviews"][0]["html_url"])
            self.assertIsNone(doc["checks"][0]["details_url"])

    def test_case_insensitive_schemes_query_keys_and_trailing_fqdn_dots(self):
        # Oracle (R2-BLOCKING-1 + R2-BLOCKING-2 / #32402): RFC 3986 case-insensitive
        # HTTP(S) schemes, mixed-case signed query parameter names, percent-encoded
        # forbidden paths, and trailing-dot DNS FQDNs MUST all be blocked by BOTH
        # sanitize_url() and sanitize_text(), while safe public URLs stay intact.
        forbidden_urls = [
            "HTTPS://objects.githubusercontent.com/secret/blob",
            "HTTPS://pipelinesghubeus23.actions.githubusercontent.com/run/1",
            "Https://s3.amazonaws.com/b/k?X-Amz-Signature=SECRET123",
            "https://s3.amazonaws.com/b/k?X-AMZ-SIGNATURE=SECRET123",
            "https://example.com/a?Sig=SECRET456&Token=TOK789",
            "HTTP://acct.blob.core.windows.net/c/b?sig=SECRET456",
            "HTTPS://github.com/org/repo/actions/runs/99/logs",
            "HTTPS://github.com/org/repo/actions/artifacts/7/zip",
            "https://github.com/org/repo/actions/runs/99/%6cogs",
            "https://objects.githubusercontent.com./secret",
            "https://objects.githubusercontent.com.:443/secret",
            "HTTPS://OBJECTS.GITHUBUSERCONTENT.COM./secret",
            "https://pipelinesghubeus23.actions.githubusercontent.com./run/1",
            "https://actions.githubusercontent.com./run/1",
            "https://acct.blob.core.windows.net./c/b",
            "https://.../empty-host-after-dot-strip",
        ]
        for bad_url in forbidden_urls:
            with self.subTest(bad_url=bad_url):
                self.assertTrue(export_pr_metadata.is_forbidden_url(bad_url))
                self.assertIsNone(export_pr_metadata.sanitize_url(bad_url))
                redacted = export_pr_metadata.sanitize_text(f"See {bad_url} now")
                self.assertEqual(redacted, "See [redacted-url] now")

        safe_url = "HTTPS://github.com/developing-today/code/pull/36003"
        self.assertFalse(export_pr_metadata.is_forbidden_url(safe_url))
        self.assertEqual(export_pr_metadata.sanitize_url(safe_url), safe_url)
        self.assertEqual(
            export_pr_metadata.sanitize_text(f"PR link {safe_url}"),
            f"PR link {safe_url}",
        )

    def test_email_redaction_preserves_git_ssh_urls_and_semver_tags(self):
        # Oracle (R2-MINOR-1 / #32402): sanitize_text() MUST redact real emails
        # and mailto: links (including with trailing punctuation/colon+space)
        # while NEVER corrupting Git SSH clone URLs, SCP paths, semver/package
        # tags, or @mentions.
        preserved_cases = [
            "git clone git@github.com:developing-today/code.git",
            "git remote add origin git@gitlab.com:org/repo.git",
            "scp build.tar.gz deploy@staging.example.org:/tmp/",
            "npm i foo@1.2.3-beta.rc",
            "Use pkg@1.2.3-beta.rc for testing",
            "https://cdn.jsdelivr.net/npm/foo@1.2.3-beta.rc/index.js",
            "uses: actions/checkout@v4",
            "uses: actions/checkout@v4.1.0",
            "uses: actions/checkout@v4.1.0-rc.alpha",
            "uses: actions/checkout@11bd71901bbe5b1630ceea73d27597364c9af683",
            "npm i @types/node@22.1.0",
            "Install @cloudflare/workers-types",
            "cc @dezren39 and @developing-today/maintainers",
        ]
        for text in preserved_cases:
            with self.subTest(preserved=text):
                self.assertEqual(export_pr_metadata.sanitize_text(text), text)

        redacted_cases = [
            ("Contact alice@corp.internal", "Contact [redacted-email]"),
            ("Contact bob@private.org.", "Contact [redacted-email]."),
            ("Contact dev+tag@sub.example.co.uk!", "Contact [redacted-email]!"),
            (
                "Contact alice@corp.com: please reply",
                "Contact [redacted-email]: please reply",
            ),
            ("Contact alice@corp.com:", "Contact [redacted-email]:"),
            ("Mail mailto:bob@private.org now", "Mail [redacted-email] now"),
            ("Mail MAILTO:BOB@PRIVATE.ORG.", "Mail [redacted-email]."),
            (
                "Legacy user@163.com and ops@1password.com",
                "Legacy [redacted-email] and [redacted-email]",
            ),
        ]
        for raw, expected in redacted_cases:
            with self.subTest(raw=raw):
                self.assertEqual(export_pr_metadata.sanitize_text(raw), expected)

        # Mixed line with both preserved tokens and real emails/forbidden URLs
        mixed_in = (
            "Clone git@github.com:developing-today/code.git with pkg@1.2.3-beta.rc, "
            "report to dev+tag@sub.example.co.uk (never HTTPS://objects.githubusercontent.com./secret)."
        )
        mixed_out = export_pr_metadata.sanitize_text(mixed_in)
        self.assertEqual(
            mixed_out,
            "Clone git@github.com:developing-today/code.git with pkg@1.2.3-beta.rc, "
            "report to [redacted-email] (never [redacted-url]).",
        )

    def test_nested_base_repo_non_public_fails_closed_in_direct_export(self):
        # Oracle (R2-MINOR-2 defense-in-depth / #32402): raw PR objects with
        # non-public base.repo or head.repo never export even if visibility=public.
        with tempfile.TemporaryDirectory() as tmp:
            out_dir = Path(tmp) / "out"
            summary = export_pr_metadata.export_pr_metadata(
                repo="owner/repo",
                snapshot={
                    "visibility": "public",
                    "pulls": [
                        {
                            "number": 50,
                            "visibility": "public",
                            "head_sha": SHA_A,
                            "base": {
                                "repo": {"full_name": "owner/repo", "private": True}
                            },
                            "head": {
                                "repo": {"full_name": "owner/repo", "private": False}
                            },
                        },
                        {
                            "number": 51,
                            "visibility": "public",
                            "head_sha": SHA_A,
                            "base": {
                                "repo": {
                                    "full_name": "owner/repo",
                                    "visibility": "internal",
                                }
                            },
                            "head": {
                                "repo": {
                                    "full_name": "owner/repo",
                                    "visibility": "public",
                                }
                            },
                        },
                    ],
                },
                output_dir=out_dir,
            )
            self.assertEqual(summary["exported_count"], 0)
            self.assertEqual(summary["skipped_non_public_numbers"], [50, 51])


if __name__ == "__main__":
    unittest.main()
