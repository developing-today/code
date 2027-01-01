#!/usr/bin/env python3
"""Live rehost clone & multi-GB verification contract.

Oracles:
- Every repo runs real `git ls-remote --symref` asserting exact HEAD symref,
  HEAD oid, heads/tags (with peeled tag targets), and eligible refs/pull/*/head
  (when --include-pull-refs is enabled), with zero leaked tombstoned or fork refs.
- Small/normal repos (< threshold) or --verify-mode full run full cold
  `git clone --bare --quiet` and check full local ref equality.
- Multi-GB repos (>= threshold) under auto/incremental run either real
  incremental delta `git fetch` (verify_mode_used="incremental_fetch") or a
  bounded Smart-HTTP POST /git-upload-pack header probe validating 0008NAK\\n,
  PACK magic, version 2/3, and object_count > 0 (fail-closed on any bad header
  or in-band ERR).
- `_run_git` preserves both head and tail of stderr so fatal: errors are never
  masked by Receiving objects progress lines.
- `--check-api` verifies /status (stale=false), /pulls?limit=5 (body_available
  and non-null body), and /pulls/<N>/{comments,reviews,checks}
  (source="pulls_meta_manifest", completeness in complete/partial, stale=false).
- Strict #3352 CLI rejects invalid options with exit 2 before any side effect.

Run: python3 -I infra/github-backup/tests/test_verify_rehost_clones.py
"""

import http.server
import io
import json
import os
import struct
import subprocess
import sys
import tempfile
import threading
import unittest
from contextlib import redirect_stderr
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


def ls_remote_output(head_ref, head, ref_list):
    lines = [f"ref: {head_ref}\tHEAD", f"{head}\tHEAD"]
    for r in ref_list:
        lines.append(f"{r['oid']}\t{r['name']}")
        if r.get("peeled"):
            lines.append(f"{r['peeled']}\t{r['name']}^{{}}")
    return "\n".join(lines)


def git_exec(*args, cwd=None, input_bytes=None):
    return subprocess.run(
        ["git", *args],
        cwd=cwd,
        input=input_bytes,
        capture_output=True,
        check=True,
    )


class VerifyRehostClonesTests(unittest.TestCase):
    def test_all_live_clones_match_source_heads_and_full_ref_sets(self):
        # Oracle: every fleet repo passes ls-remote --symref + full clone --bare --quiet.
        repos = verify_rehost_clones.FLEET_REPOS
        expected = [refs(f"{index:040x}") for index in range(1, len(repos) + 1)]
        expected_by_url = {
            f"{verify_rehost_clones.BASE_URL}/{repo}": exp
            for repo, exp in zip(repos, expected)
        }
        collect = [value for pair in zip(expected, expected) for value in pair]
        clones = []
        ls_calls = []

        def fake_git(args):
            if args[:2] == ["ls-remote", "--symref"]:
                ls_calls.append(args)
                exp = expected_by_url[args[2]]
                return ls_remote_output(exp[0], exp[1], exp[2])
            if args[0] == "clone":
                clones.append(args)
                return ""
            return ""

        with tempfile.TemporaryDirectory() as root:
            with (
                patch.object(verify_rehost_clones, "valid_mirror", return_value=True),
                patch.object(
                    verify_rehost_clones.rehost_publish,
                    "collect_refs",
                    side_effect=collect,
                ),
                patch.object(verify_rehost_clones, "_run_git", side_effect=fake_git),
            ):
                self.assertEqual(verify_rehost_clones.run_all(root), 0)

        self.assertEqual(len(ls_calls), len(repos))
        self.assertEqual(len(clones), len(repos))
        self.assertEqual(
            [args[3] for args in clones],
            [f"{verify_rehost_clones.BASE_URL}/{repo}" for repo in repos],
        )
        self.assertTrue(
            all(args[:3] == ["clone", "--bare", "--quiet"] for args in clones)
        )

    def test_ref_mismatch_fails_but_later_endpoints_are_still_cloned(self):
        # Oracle: mismatch on first repo fails the run (exit 1) while still
        # verifying all remaining fleet repos.
        repos = verify_rehost_clones.FLEET_REPOS
        expected = [refs(f"{index:040x}") for index in range(1, len(repos) + 1)]
        expected_by_url = {
            f"{verify_rehost_clones.BASE_URL}/{repo}": exp
            for repo, exp in zip(repos, expected)
        }
        mismatch = refs("f" * 40)
        collect = [expected[0], mismatch]
        for item in expected[1:]:
            collect.extend((item, item))
        clones = []

        def fake_git(args):
            if args[:2] == ["ls-remote", "--symref"]:
                exp = expected_by_url[args[2]]
                return ls_remote_output(exp[0], exp[1], exp[2])
            if args[0] == "clone":
                clones.append(args)
                return ""
            return ""

        with tempfile.TemporaryDirectory() as root:
            with (
                patch.object(verify_rehost_clones, "valid_mirror", return_value=True),
                patch.object(
                    verify_rehost_clones.rehost_publish,
                    "collect_refs",
                    side_effect=collect,
                ),
                patch.object(verify_rehost_clones, "_run_git", side_effect=fake_git),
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

    def test_run_git_preserves_stderr_tail_fatal_error(self):
        # Oracle: long progress spam at the front of stderr MUST NOT hide a
        # `fatal:` error at the tail of stderr.
        progress_spam = "\n".join(
            f"Receiving objects: {i:3d}% ({i * 1000}/646061), 17.45 MiB | 34.00 MiB/s"
            for i in range(40)
        )
        tail_error = "fatal: early EOF\nfatal: fetch-pack: invalid index-pack output"
        stderr = f"Cloning into bare repository...\n{progress_spam}\n{tail_error}\n"

        def fake_run(_argv, **_kwargs):
            return unittest.mock.Mock(returncode=128, stdout="", stderr=stderr)

        with patch.object(verify_rehost_clones.subprocess, "run", fake_run):
            with self.assertRaises(RuntimeError) as ctx:
                verify_rehost_clones._run_git(["clone", "--bare", "URL", "PATH"])
        msg = str(ctx.exception)
        self.assertIn("fatal: early EOF", msg)
        self.assertIn("invalid index-pack output", msg)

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
        expected_by_url = {
            f"{verify_rehost_clones.BASE_URL}/{repo}": exp
            for repo, exp in zip(repos, expected)
        }
        collect = [value for pair in zip(expected, expected) for value in pair]
        real_rmtree = verify_rehost_clones.shutil.rmtree
        state = {"failed_once": False}

        def flaky_rmtree(path, **kwargs):
            if not state["failed_once"]:
                state["failed_once"] = True
                raise OSError(39, "Directory not empty")
            return real_rmtree(path, **kwargs)

        def fake_git(args):
            if args[:2] == ["ls-remote", "--symref"]:
                exp = expected_by_url[args[2]]
                return ls_remote_output(exp[0], exp[1], exp[2])
            return ""

        with tempfile.TemporaryDirectory() as root:
            with (
                patch.object(verify_rehost_clones, "valid_mirror", return_value=True),
                patch.object(
                    verify_rehost_clones.rehost_publish,
                    "collect_refs",
                    side_effect=collect,
                ),
                patch.object(verify_rehost_clones, "_run_git", side_effect=fake_git),
                patch.object(verify_rehost_clones.shutil, "rmtree", flaky_rmtree),
                patch.object(verify_rehost_clones.time, "sleep", lambda s: None),
            ):
                self.assertEqual(verify_rehost_clones.run_all(root), 0)
        self.assertTrue(state["failed_once"])

    def test_multi_gb_ls_remote_upload_pack_probe_and_api_parity_plus_negatives(self):
        # Oracle: for repos >= --large-pack-threshold-bytes, verify_rehost_clones
        # validates ls-remote --symref + bounded POST /git-upload-pack header
        # (0008NAK\n + PACK + version 2/3 + object_count > 0) + /status + /pulls +
        # /pulls/<N>/{comments,reviews,checks}, records verify_mode_used, and fails
        # closed on corrupt headers, stale API, missing body, or unavailable manifests.
        head = "a" * 40
        valid_pack_body = (
            b"0008NAK\nPACK" + struct.pack(">II", 2, 17) + (b"\x00" * 1024)
        )
        state = {
            "upload_pack_status": 200,
            "upload_pack_ct": "application/x-git-upload-pack-result",
            "upload_pack_body": valid_pack_body,
            "status_stale": False,
            "pulls_body_available": True,
            "pulls_body": "Real public PR body",
            "meta_source": "pulls_meta_manifest",
            "meta_completeness": "complete",
            "meta_stale": False,
            "upload_pack_hits": 0,
            "api_headers": [],
            "deny_api": False,
        }

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                length = int(self.headers.get("Content-Length") or "0")
                _ = self.rfile.read(length)
                state["upload_pack_hits"] += 1
                self.send_response(state["upload_pack_status"])
                self.send_header("Content-Type", state["upload_pack_ct"])
                self.end_headers()
                try:
                    self.wfile.write(state["upload_pack_body"])
                except BrokenPipeError:
                    pass

            def do_GET(self):
                state["api_headers"].append(
                    (self.headers.get("User-Agent"), self.headers.get("Accept"))
                )
                if state["deny_api"]:
                    self.send_response(403)
                    self.end_headers()
                    self.wfile.write(b"policy denied")
                    return
                if self.path == "/api/v1/developing-today/code/status":
                    payload = {
                        "ok": True,
                        "repo": "developing-today/code",
                        "read_only": True,
                        "head_ref": "refs/heads/main",
                        "head": head,
                        "stale": state["status_stale"],
                        "generation_id": "20261231T120000Z-aaaaaaaa-0001",
                        "pull_refs_count": 0,
                        "tombstones_count": 0,
                        "pack_bytes": 4_461_399_533,
                    }
                elif self.path.startswith("/api/v1/developing-today/code/pulls?"):
                    payload = {
                        "ok": True,
                        "repo": "developing-today/code",
                        "generated_at": "2026-12-31T12:00:00Z",
                        "stale": False,
                        "source": "pulls_manifest",
                        "pulls": [
                            {
                                "number": 42,
                                "title": "Fix",
                                "body": state["pulls_body"],
                                "body_available": state["pulls_body_available"],
                            }
                        ],
                    }
                elif "/pulls/42/" in self.path:
                    payload = {
                        "ok": True,
                        "repo": "developing-today/code",
                        "number": 42,
                        "source": state["meta_source"],
                        "completeness": state["meta_completeness"],
                        "stale": state["meta_stale"],
                    }
                else:
                    self.send_response(404)
                    self.end_headers()
                    return
                body = json.dumps(payload).encode("utf-8")
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, _fmt, *_args):
                pass

        server = http.server.HTTPServer(("127.0.0.1", 0), Handler)
        port = server.server_address[1]
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        self.addCleanup(server.shutdown)
        self.addCleanup(server.server_close)
        base_url = f"http://127.0.0.1:{port}"

        with tempfile.TemporaryDirectory() as root:
            pub_summary = os.path.join(root, "publish-summary.json")
            with open(pub_summary, "w", encoding="utf-8") as fh:
                json.dump(
                    {
                        "repo": "developing-today/code",
                        "pack_bytes": 4_461_399_533,
                        "full_fallback_pack_bytes": 4_461_399_533,
                        "incremental": False,
                    },
                    fh,
                )
            pulls_file = os.path.join(root, "pulls.json")
            with open(pulls_file, "w", encoding="utf-8") as fh:
                json.dump(
                    {
                        "pulls": [
                            {
                                "number": 42,
                                "head_repo": "developing-today/code",
                                "is_fork": False,
                                "visibility": "public",
                                "body": "Real public PR body",
                            }
                        ]
                    },
                    fh,
                )
            meta_dir = os.path.join(root, "pulls-meta-out")
            os.makedirs(
                os.path.join(meta_dir, "developing-today", "code", "pulls-meta"),
                exist_ok=True,
            )
            with open(
                os.path.join(
                    meta_dir, "developing-today", "code", "pulls-meta", "42.json"
                ),
                "w",
                encoding="utf-8",
            ) as fh:
                json.dump({"number": 42, "visibility": "public"}, fh)

            verify_summary = os.path.join(root, "verify-summary.json")
            exp = refs(head)

            def fake_git(args):
                if args[:2] == ["ls-remote", "--symref"]:
                    return ls_remote_output(exp[0], exp[1], exp[2])
                raise AssertionError(f"must not cold-clone multi-GB repo: {args}")

            with (
                patch.object(verify_rehost_clones, "valid_mirror", return_value=True),
                patch.object(
                    verify_rehost_clones.rehost_publish,
                    "collect_refs",
                    return_value=exp,
                ),
                patch.object(verify_rehost_clones, "_run_git", side_effect=fake_git),
            ):
                rc = verify_rehost_clones.main(
                    [
                        "--root",
                        root,
                        "--repo",
                        "developing-today/code",
                        "--base-url",
                        base_url,
                        "--publish-summary",
                        pub_summary,
                        "--pulls-metadata",
                        pulls_file,
                        "--pulls-meta-dir",
                        meta_dir,
                        "--check-api",
                        "--expected-generation-id",
                        "20261231T120000Z-aaaaaaaa-0001",
                        "--summary-json",
                        verify_summary,
                    ]
                )
            self.assertEqual(rc, 0)
            self.assertEqual(state["upload_pack_hits"], 1)
            with open(verify_summary, encoding="utf-8") as fh:
                vs = json.load(fh)
            self.assertTrue(vs["ok"])
            self.assertEqual(
                vs["results"][0]["verify_mode_used"],
                "ls_remote_and_upload_pack_probe",
            )
            self.assertEqual(vs["results"][0]["pulls_meta_api_checked_numbers"], [42])

            # Oracle: real requests identify the verifier across status, pulls
            # and metadata. An explicit denial stays visible after one request.
            self.assertGreaterEqual(len(state["api_headers"]), 5)
            self.assertEqual(
                set(state["api_headers"]),
                {("fleet-verify-rehost-clones/1.0", "application/json")},
            )
            calls = len(state["api_headers"])
            state["deny_api"] = True
            try:
                with self.assertRaisesRegex(RuntimeError, "HTTP 403: policy denied"):
                    verify_rehost_clones.verify_api_status(
                        base_url, "developing-today/code", exp[0], exp[1]
                    )
            finally:
                state["deny_api"] = False
            self.assertEqual(len(state["api_headers"]), calls + 1)

            # Negative tests on upload-pack probe (fail-closed)
            bad_cases = [
                ("bad content-type", {"upload_pack_ct": "text/plain"}),
                ("in-band ERR", {"upload_pack_body": b"0015ERR object missing\n"}),
                (
                    "bad PACK magic",
                    {"upload_pack_body": b"0008NAK\nNOPE" + struct.pack(">II", 2, 1)},
                ),
                (
                    "bad pack version",
                    {"upload_pack_body": b"0008NAK\nPACK" + struct.pack(">II", 99, 1)},
                ),
                (
                    "zero objects",
                    {"upload_pack_body": b"0008NAK\nPACK" + struct.pack(">II", 2, 0)},
                ),
                ("truncated", {"upload_pack_body": b"0008NAK\nPA"}),
            ]
            for label, overrides in bad_cases:
                with self.subTest(label=label):
                    saved = dict(state)
                    state.update(overrides)
                    try:
                        with self.assertRaises(RuntimeError):
                            verify_rehost_clones.probe_upload_pack_header(
                                base_url, "developing-today/code", head
                            )
                    finally:
                        state.update(saved)

            # Negative API tests: stale status, missing PR body, unavailable pulls-meta
            with self.subTest(api_neg="stale_status"):
                state["status_stale"] = True
                try:
                    with self.assertRaisesRegex(RuntimeError, "stale != false"):
                        verify_rehost_clones.verify_api_status(
                            base_url, "developing-today/code", "refs/heads/main", head
                        )
                finally:
                    state["status_stale"] = False

            with self.subTest(api_neg="missing_pr_body"):
                state["pulls_body_available"] = False
                state["pulls_body"] = None
                try:
                    with self.assertRaisesRegex(
                        RuntimeError, "missing body/body_available"
                    ):
                        verify_rehost_clones.verify_api_pulls(
                            base_url,
                            "developing-today/code",
                            [
                                {
                                    "number": 42,
                                    "head_repo": "developing-today/code",
                                    "is_fork": False,
                                    "visibility": "public",
                                    "body": "Real public PR body",
                                }
                            ],
                        )
                finally:
                    state["pulls_body_available"] = True
                    state["pulls_body"] = "Real public PR body"

            with self.subTest(api_neg="unavailable_pulls_meta"):
                state["meta_source"] = "unavailable"
                try:
                    with self.assertRaisesRegex(RuntimeError, "source mismatch"):
                        verify_rehost_clones.verify_api_pulls_meta(
                            base_url, "developing-today/code", meta_dir
                        )
                finally:
                    state["meta_source"] = "pulls_meta_manifest"

    def test_real_incremental_delta_fetch_mode_with_real_git_server(self):
        # Oracle: when verify_mode="incremental" and publish_summary exposes a
        # commit-only delta base_oids set, verify_rehost_clones seeds a temp bare
        # repo from local mirror's base_oids and runs a REAL `git fetch` over HTTP,
        # recording verify_mode_used == "incremental_fetch".
        with tempfile.TemporaryDirectory() as root:
            src = os.path.join(root, "src")
            os.makedirs(src)
            git_exec("init", "-b", "main", cwd=src)
            git_exec("config", "user.name", "t", cwd=src)
            git_exec("config", "user.email", "t@example.invalid", cwd=src)
            with open(os.path.join(src, "f.txt"), "w", encoding="utf-8") as fh:
                fh.write("gen1\n")
            git_exec("add", "f.txt", cwd=src)
            git_exec("commit", "-m", "gen1", cwd=src)
            gen1 = git_exec("rev-parse", "HEAD", cwd=src).stdout.decode().strip()

            with open(os.path.join(src, "f.txt"), "w", encoding="utf-8") as fh:
                fh.write("gen1\ngen2\n")
            git_exec("commit", "-am", "gen2", cwd=src)
            gen2 = git_exec("rev-parse", "HEAD", cwd=src).stdout.decode().strip()

            mirror = os.path.join(root, "owner", "repo.git")
            os.makedirs(os.path.dirname(mirror), exist_ok=True)
            git_exec("clone", "--mirror", src, mirror)

            delta_pack = git_exec(
                "pack-objects",
                "--revs",
                "--delta-base-offset",
                "--stdout",
                cwd=src,
                input_bytes=f"{gen2}\n^{gen1}\n".encode("ascii"),
            ).stdout

            def pkt(s):
                b = s.encode("utf-8")
                return f"{len(b) + 4:04x}".encode("ascii") + b

            adv = (
                pkt("# service=git-upload-pack\n")
                + b"0000"
                + pkt(
                    f"{gen2} HEAD\x00ofs-delta symref=HEAD:refs/heads/main agent=test/1\n"
                )
                + pkt(f"{gen2} refs/heads/main\n")
                + b"0000"
            )
            seen_haves = []

            class GitHandler(http.server.BaseHTTPRequestHandler):
                def do_GET(self):
                    self.send_response(200)
                    self.send_header(
                        "Content-Type", "application/x-git-upload-pack-advertisement"
                    )
                    self.end_headers()
                    self.wfile.write(adv)

                def do_POST(self):
                    length = int(self.headers.get("Content-Length") or "0")
                    raw = self.rfile.read(length).decode("utf-8", errors="replace")
                    if f"have {gen1}" in raw:
                        seen_haves.append(gen1)
                    self.send_response(200)
                    self.send_header(
                        "Content-Type", "application/x-git-upload-pack-result"
                    )
                    self.end_headers()
                    self.wfile.write(pkt("NAK\n") + delta_pack)

                def log_message(self, _fmt, *_args):
                    pass

            srv = http.server.HTTPServer(("127.0.0.1", 0), GitHandler)
            port = srv.server_address[1]
            t = threading.Thread(target=srv.serve_forever, daemon=True)
            t.start()
            self.addCleanup(srv.shutdown)
            self.addCleanup(srv.server_close)

            pub_summary = os.path.join(root, "publish-summary.json")
            with open(pub_summary, "w", encoding="utf-8") as fh:
                json.dump(
                    {
                        "repo": "owner/repo",
                        "incremental": True,
                        "pack_bytes": 5_000_000_000,
                        "delta_pack_bytes": len(delta_pack),
                        "delta_base_oids": [gen1],
                    },
                    fh,
                )
            verify_summary = os.path.join(root, "verify-summary.json")
            rc = verify_rehost_clones.main(
                [
                    "--root",
                    root,
                    "--repo",
                    "owner/repo",
                    "--base-url",
                    f"http://127.0.0.1:{port}",
                    "--publish-summary",
                    pub_summary,
                    "--verify-mode",
                    "auto",
                    "--summary-json",
                    verify_summary,
                ]
            )
            self.assertEqual(rc, 0)
            self.assertEqual(seen_haves, [gen1])
            with open(verify_summary, encoding="utf-8") as fh:
                vs = json.load(fh)
            self.assertEqual(vs["results"][0]["verify_mode_used"], "incremental_fetch")

    def test_daily_mode_ignores_live_pull_refs_and_honors_preserved_sync_marker(self):
        # Oracle: when invoked from github-backup-hosted-publisher.yml (without
        # --include-pull-refs), live advertised refs/pull/*/head do not fail
        # ls-remote verification, and a preserved live sync marker allows a newer
        # live github-hosted-sync HEAD.
        local_head = "1" * 40
        live_head = "2" * 40
        ls_with_pulls = "\n".join(
            [
                "ref: refs/heads/main\tHEAD",
                f"{live_head}\tHEAD",
                f"{live_head}\trefs/heads/main",
                f"{live_head}\trefs/pull/99/head",
            ]
        )
        with tempfile.TemporaryDirectory() as root:
            with open(
                os.path.join(root, verify_rehost_clones.PRESERVED_SYNC_FILENAME),
                "w",
                encoding="utf-8",
            ) as fh:
                json.dump(
                    {
                        "developing-today/fleet": {
                            "head": live_head,
                            "head_ref": "refs/heads/main",
                            "source_provenance": "github-hosted-sync",
                        }
                    },
                    fh,
                )

            def fake_git(args):
                if args[:2] == ["ls-remote", "--symref"]:
                    return ls_with_pulls
                return ""

            with (
                patch.object(verify_rehost_clones, "valid_mirror", return_value=True),
                patch.object(
                    verify_rehost_clones.rehost_publish,
                    "collect_refs",
                    side_effect=[refs(local_head), refs(live_head)],
                ),
                patch.object(verify_rehost_clones, "_run_git", side_effect=fake_git),
            ):
                got_head, got_count = verify_rehost_clones.verify_repo(
                    "developing-today/fleet", root, root
                )
            self.assertEqual(got_head, live_head)
            self.assertEqual(got_count, 1)

    def test_unknown_and_invalid_arguments_fail_before_tempdir_or_git(self):
        # Oracle (#3352): invalid CLI arguments exit 2 before any tempdir, git, or HTTP call.
        with tempfile.TemporaryDirectory() as parent:
            root = os.path.join(parent, "not-created")
            bad_argvs = [
                ["--root", root, "--unexpected"],
                ["--root", root, "--verify-mode", "bogus"],
                ["--root", root, "--large-pack-threshold-bytes", "0"],
                [
                    "--root",
                    root,
                    "--publish-summary",
                    os.path.join(parent, "missing.json"),
                ],
                [
                    "--root",
                    root,
                    "--pulls-meta-dir",
                    os.path.join(parent, "missing-dir"),
                ],
            ]
            for argv in bad_argvs:
                with self.subTest(argv=argv):
                    with (
                        patch.object(verify_rehost_clones, "_run_git") as git,
                        redirect_stderr(io.StringIO()),
                    ):
                        self.assertEqual(verify_rehost_clones.main(argv), 2)
                    self.assertFalse(os.path.exists(root))
                    git.assert_not_called()

    def test_verify_api_pulls_rejects_source_unavailable_and_respects_publish_summary(
        self,
    ):
        # Oracle (Reviewer B2 + Challenger BLOCKING-2 + Minor #2):
        # 1. verify_api_pulls MUST reject source="unavailable" even when all local
        #    PRs have body=None.
        # 2. verify_api_pulls_meta MUST sample from publish_summary["pulls_meta_exported_numbers"]
        #    when present so a locally-present-but-unpublished manifest (e.g. deleted fork #999)
        #    does NOT fail verification.
        # 3. When publish_summary signals purge_all_pulls_meta=True / pulls_json_purged=True,
        #    verify_api_pulls verifies source=="unavailable" & pulls==[] and verify_api_pulls_meta
        #    returns [] without querying purged PR endpoints.
        state = {
            "pulls_source": "unavailable",
            "pulls_list": [],
            "queried_meta_paths": [],
        }

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                if self.path.startswith("/api/v1/org/repo/pulls?"):
                    payload = {
                        "ok": True,
                        "repo": "org/repo",
                        "generated_at": "2026-12-31T12:00:00Z",
                        "stale": False,
                        "source": state["pulls_source"],
                        "pulls": state["pulls_list"],
                    }
                elif self.path.startswith("/api/v1/org/repo/pulls/42/"):
                    state["queried_meta_paths"].append(self.path)
                    payload = {
                        "ok": True,
                        "repo": "org/repo",
                        "number": 42,
                        "source": "pulls_meta_manifest",
                        "completeness": "complete",
                        "stale": False,
                    }
                elif self.path.startswith("/api/v1/org/repo/pulls/999/"):
                    state["queried_meta_paths"].append(self.path)
                    payload = {
                        "ok": True,
                        "repo": "org/repo",
                        "number": 999,
                        "source": "unavailable",
                        "completeness": "unavailable",
                        "stale": True,
                    }
                else:
                    self.send_response(404)
                    self.end_headers()
                    return
                body = json.dumps(payload).encode("utf-8")
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, _fmt, *_args):
                pass

        srv = http.server.HTTPServer(("127.0.0.1", 0), Handler)
        base_url = f"http://127.0.0.1:{srv.server_address[1]}"
        t = threading.Thread(target=srv.serve_forever, daemon=True)
        t.start()
        self.addCleanup(srv.shutdown)
        self.addCleanup(srv.server_close)

        # 1. Even with all body=None PRs, source="unavailable" MUST fail closed!
        with self.assertRaisesRegex(RuntimeError, "source mismatch"):
            verify_rehost_clones.verify_api_pulls(
                base_url,
                "org/repo",
                [
                    {
                        "number": 1,
                        "head_repo": "org/repo",
                        "visibility": "public",
                        "body": None,
                    }
                ],
            )

        # 2. Local pulls-meta-dir has BOTH 42.json and unpublished deleted-fork 999.json:
        #    publish_summary["pulls_meta_exported_numbers"] = [42] -> ONLY 42 is queried!
        with tempfile.TemporaryDirectory() as tmp:
            local_meta = os.path.join(tmp, "org", "repo", "pulls-meta")
            os.makedirs(local_meta, exist_ok=True)
            for num in (42, 999):
                with open(
                    os.path.join(local_meta, f"{num}.json"), "w", encoding="utf-8"
                ) as fh:
                    json.dump({"number": num, "visibility": "public"}, fh)

            sampled = verify_rehost_clones.verify_api_pulls_meta(
                base_url,
                "org/repo",
                tmp,
                publish_summary={
                    "repo": "org/repo",
                    "pulls_meta_exported_numbers": [42],
                },
            )
            self.assertEqual(sampled, [42])
            self.assertFalse(any("/999/" in p for p in state["queried_meta_paths"]))

            # When nothing was exported (e.g., only deleted fork #999 existed locally):
            state["queried_meta_paths"].clear()
            sampled_empty = verify_rehost_clones.verify_api_pulls_meta(
                base_url,
                "org/repo",
                tmp,
                publish_summary={"repo": "org/repo", "pulls_meta_exported_numbers": []},
            )
            self.assertEqual(sampled_empty, [])
            self.assertEqual(state["queried_meta_paths"], [])

            # 3. Repo became non-public (purge_all_pulls_meta=True / pulls_json_purged=True):
            purge_summary = {
                "repo": "org/repo",
                "purge_all_pulls_meta": True,
                "pulls_json_purged": True,
                "pulls_meta_exported_numbers": [],
            }
            doc = verify_rehost_clones.verify_api_pulls(
                base_url,
                "org/repo",
                [
                    {
                        "number": 42,
                        "head_repo": "org/repo",
                        "visibility": "public",
                        "body": "secret",
                    }
                ],
                publish_summary=purge_summary,
            )
            self.assertEqual(doc["source"], "unavailable")
            self.assertEqual(
                verify_rehost_clones.verify_api_pulls_meta(
                    base_url, "org/repo", tmp, publish_summary=purge_summary
                ),
                [],
            )
            # And if stale pulls were STILL served after purge, verify_api_pulls fails closed!
            state["pulls_source"] = "pulls_manifest"
            state["pulls_list"] = [{"number": 42, "body": "leaked"}]
            with self.assertRaisesRegex(RuntimeError, "unavailable/empty"):
                verify_rehost_clones.verify_api_pulls(
                    base_url,
                    "org/repo",
                    [
                        {
                            "number": 42,
                            "head_repo": "org/repo",
                            "visibility": "public",
                            "body": "secret",
                        }
                    ],
                    publish_summary=purge_summary,
                )


if __name__ == "__main__":
    unittest.main()
