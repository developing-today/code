"""Pure-function tests for fleet_paperwork (no network, no secrets).

Run: python3 -m unittest discover -s tests -v
"""

import io
import os
import socket
import sys
import tempfile
import threading
import time
import unittest
import unittest.mock
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import fleet_paperwork as fp


class TestB64Url(unittest.TestCase):
    def test_no_padding_and_urlsafe(self):
        self.assertEqual(fp.b64url(b"\xfb\xff\xfe"), "-__-")
        self.assertNotIn("=", fp.b64url(b"a"))
        self.assertNotIn("+", fp.b64url(b"\xfb" * 10))
        self.assertNotIn("/", fp.b64url(b"\xff" * 10))

    def test_roundtrip_shape(self):
        import base64

        raw = b'{"alg":"RS256","typ":"JWT"}'
        enc = fp.b64url(raw)
        pad = "=" * (-len(enc) % 4)
        self.assertEqual(base64.urlsafe_b64decode(enc + pad), raw)


class TestLedgerPacing(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.NamedTemporaryFile("w", suffix=".tsv", delete=False)
        self.old_env = os.environ.get("FLEET_PAPERWORK_LEDGER")
        os.environ["FLEET_PAPERWORK_LEDGER"] = self.tmp.name

    def tearDown(self):
        self.tmp.close()
        try:
            os.unlink(self.tmp.name)
        except FileNotFoundError:
            pass
        if self.old_env is None:
            os.environ.pop("FLEET_PAPERWORK_LEDGER", None)
        else:
            os.environ["FLEET_PAPERWORK_LEDGER"] = self.old_env

    def test_missing_ledger_has_no_last_write(self):
        os.unlink(self.tmp.name)
        self.assertIsNone(fp.last_write_epoch(Path(self.tmp.name)))

    def test_append_then_read_back(self):
        fp.ledger_append("create", "developing-today/code", "42", "a title")
        last = fp.last_write_epoch(Path(self.tmp.name))
        self.assertIsNotNone(last)
        self.assertAlmostEqual(last, time.time(), delta=5)

    def test_pace_waits_remainder(self):
        fp.ledger_append("create", "developing-today/code", "42", "t")
        last = fp.last_write_epoch(Path(self.tmp.name))
        start = time.time()
        fp.pace(1.0)
        elapsed = time.time() - start
        # Waits out the remainder of the 1 s window since the ledger write:
        # substantial, but no more than the stamp-derived remainder plus a
        # small wake-up tolerance (a fixed 1.0 bound flakes on overshoot).
        self.assertGreaterEqual(elapsed, 0.4)
        self.assertLess(elapsed, 1.0 - (start - last) + 0.1)

    def test_append_records_subsecond_precision(self):
        fp.ledger_append("create", "developing-today/code", "42", "t")
        stamp = Path(self.tmp.name).read_text().strip().split("	")[0]
        # A fractional-second part must be present: whole-second stamps
        # truncate up to ~1 s of age and defeat pace() spacing (#5109).
        self.assertIn(".", stamp)
        last = fp.last_write_epoch(Path(self.tmp.name))
        self.assertIsNotNone(last)
        self.assertAlmostEqual(last, time.time(), delta=0.5)

    def test_second_precision_ledger_line_still_parses(self):
        # Lines written by older versions (timespec="seconds") must keep
        # parsing via fromisoformat.
        Path(self.tmp.name).write_text(
            "2026-01-01T00:00:00+00:00\tcreate\tdeveloping-today/code\t1\tx\n"
        )
        last = fp.last_write_epoch(Path(self.tmp.name))
        self.assertIsNotNone(last)
        self.assertAlmostEqual(last, 1767225600.0, delta=1)

    def test_pace_zero_is_immediate(self):
        fp.ledger_append("create", "developing-today/code", "42", "t")
        start = time.time()
        fp.pace(0)
        self.assertLess(time.time() - start, 0.5)


class TestExactTitleFilter(unittest.TestCase):
    """The dedupe contract: only a byte-exact title counts as already filed."""

    def test_exact_match_only(self):
        title = "Preserved branch: queue/x — decision needed"
        items = [
            {"title": title + " (copy)", "number": 1},
            {"title": title.lower(), "number": 2},
            {"title": title, "number": 3},
        ]
        hits = [i for i in items if i.get("title") == title]
        self.assertEqual([h["number"] for h in hits], [3])


class _FakeClient:
    def token_for(self, owner):
        return "test-token"

    def assert_repo_in_scope(self, repo):
        return None


class TestFindByExactTitle(unittest.TestCase):
    """The real find_by_exact_title against stubbed Search-API payloads,
    shaped as GitHub returns them (PRs carry a `pull_request` key)."""

    TITLE = "id: exact title shared with a PR"

    def run_lookup(self, pages):
        """pages: {page_number: [items]}. Returns (hit, requested_paths)."""
        paths = []

        def fake_http(method, path, token, payload=None):
            paths.append(path)
            page = int(path.rsplit("page=", 1)[1])
            return 200, {"items": pages.get(page, [])}

        with unittest.mock.patch.object(fp, "http", fake_http):
            hit = fp.find_by_exact_title(
                _FakeClient(), "developing-today/code", self.TITLE
            )
        return hit, paths

    def test_pr_with_same_title_is_not_a_hit(self):
        pr = {
            "title": self.TITLE,
            "number": 4242,
            "pull_request": {"url": "https://api.github.com/x/pulls/4242"},
        }
        hit, paths = self.run_lookup({1: [pr]})
        self.assertIsNone(hit)
        # The query itself also scopes to issues (belt and braces).
        self.assertIn("type%3Aissue", paths[0])

    def test_exact_title_issue_is_a_hit(self):
        issue = {"title": self.TITLE, "number": 7}
        hit, _ = self.run_lookup({1: [{"title": "other", "number": 1}, issue]})
        self.assertEqual(hit["number"], 7)

    def test_pr_before_exact_issue_on_same_page_is_skipped(self):
        pr = {"title": self.TITLE, "number": 4242, "pull_request": {}}
        issue = {"title": self.TITLE, "number": 8}
        hit, _ = self.run_lookup({1: [pr, issue]})
        self.assertEqual(hit["number"], 8)

    def test_exact_issue_past_first_page_is_found(self):
        page1 = [
            {"title": f"{self.TITLE} (mention {i})", "number": i} for i in range(100)
        ]
        issue = {"title": self.TITLE, "number": 99}
        hit, paths = self.run_lookup({1: page1, 2: [issue]})
        self.assertEqual(hit["number"], 99)
        self.assertEqual(len(paths), 2)


class TestCreateReadback(unittest.TestCase):
    """#6901: the create readback must compare body, state and requested
    labels against what was sent — not just title and number — so a create
    whose body was dropped or whose labels were not applied fails loudly."""

    TITLE = "Preserved branch: queue/x — decision needed"
    BODY = "## Finding\n\nbody that the filer sent\n"
    REPO = "developing-today/code"

    def run_create(self, readback_overrides, labels=None):
        """Run cmd_create against stubbed HTTP. Returns (exit_code, paths)."""
        paths = []
        created = {"number": 42, "html_url": "https://example.test/42"}
        readback = {
            "number": 42,
            "title": self.TITLE,
            "body": self.BODY,
            "state": "open",
            "labels": [{"name": n} for n in (labels or [])],
        }
        readback.update(readback_overrides)

        def fake_http(method, path, token, body=None, expect=dict):
            paths.append((method, path))
            if method == "POST":
                return 200, created
            return 200, readback

        args = [
            "create",
            "--repo",
            self.REPO,
            "--title",
            self.TITLE,
            "--body",
            self.BODY,
            "--no-dedupe",
            "--pace",
            "0",
        ]
        for label in labels or []:
            args += ["--label", label]

        with (
            unittest.mock.patch.object(fp, "AppClient", lambda _s: _FakeClient()),
            unittest.mock.patch.object(
                fp, "find_by_exact_title", lambda *_a, **_k: None
            ),
            unittest.mock.patch.object(fp, "http", fake_http),
            unittest.mock.patch.object(fp, "ledger_append"),
        ):
            try:
                code = fp.main(args)
            except SystemExit as exc:
                code = exc.code
        return code, paths

    def test_matching_readback_passes(self):
        code, paths = self.run_create({})
        self.assertEqual(code, 0)
        self.assertEqual([m for m, _ in paths], ["POST", "GET"])

    def test_dropped_body_fails(self):
        code, _ = self.run_create({"body": ""})
        self.assertEqual(code, 1)

    def test_mangled_body_fails(self):
        code, _ = self.run_create({"body": self.BODY.strip()})
        self.assertEqual(code, 1)

    def test_non_string_body_readback_fails_cleanly(self):
        code, _ = self.run_create({"body": 42})
        self.assertEqual(code, 1)

    def test_closed_state_fails(self):
        code, _ = self.run_create({"state": "closed"})
        self.assertEqual(code, 1)

    def test_missing_labels_fail(self):
        """Labels were requested but the readback shows none applied."""
        code, _ = self.run_create({"labels": []}, labels=["kind/bug"])
        self.assertEqual(code, 1)

    def test_malformed_label_entry_fails_cleanly(self):
        code, _ = self.run_create({"labels": [{"name": None}]}, labels=["kind/bug"])
        self.assertEqual(code, 1)

    def test_applied_labels_pass(self):
        code, _ = self.run_create({}, labels=["kind/bug", "effort/xs"])
        self.assertEqual(code, 0)

    def test_extra_labels_are_tolerated(self):
        """GitHub may add labels on create; only the requested ones matter."""
        code, _ = self.run_create(
            {"labels": [{"name": "kind/bug"}, {"name": "auto-added"}]},
            labels=["kind/bug"],
        )
        self.assertEqual(code, 0)


class TestGenericCommandArgs(unittest.TestCase):
    """The generic commands must not be able to act by accident: `api`
    requires an explicit --method for every call (no default to hide a
    write behind), and both new commands require --repo so a token is
    never minted without a scope-checked target. Argparse failures raise
    SystemExit before any command runs, so these need no network."""

    def test_api_requires_method(self):
        with self.assertRaises(SystemExit):
            fp.main(
                [
                    "api",
                    "--repo",
                    "developing-today/code",
                    "--path",
                    "/repos/developing-today/code",
                ]
            )

    def test_api_requires_path(self):
        with self.assertRaises(SystemExit):
            fp.main(["api", "--repo", "developing-today/code", "--method", "GET"])

    def test_api_requires_repo(self):
        with self.assertRaises(SystemExit):
            fp.main(
                ["api", "--method", "GET", "--path", "/repos/developing-today/code"]
            )

    def test_token_requires_repo(self):
        with self.assertRaises(SystemExit):
            fp.main(["token"])


class TestResponseShapes(unittest.TestCase):
    """#6864: parseable-but-wrong-shaped API bodies die with the tool's
    own diagnostic (method, URL, HTTP status, shape) — never a raw
    AttributeError/KeyError/TypeError, including inside http()'s own
    error handler. Transport (http_raw) is stubbed, as in the probe.
    """

    def call_http(self, status, raw, **kw):
        import io
        from contextlib import redirect_stderr

        err = io.StringIO()
        result = None
        with unittest.mock.patch.object(fp, "http_raw", return_value=(status, raw)):
            with redirect_stderr(err):
                try:
                    result = fp.http("GET", "/repos/x/y/issues/1", "tok", **kw)
                except SystemExit:
                    result = None
                    return "died", err.getvalue()
        return result, err.getvalue()

    def test_error_body_list_dies_with_status_and_shape(self):
        outcome, err = self.call_http(403, '["a","b"]')
        self.assertEqual(outcome, "died")
        self.assertIn("HTTP 403", err)
        self.assertIn("array", err)
        self.assertIn('["a","b"]', err)  # raw excerpt still surfaced

    def test_error_body_string_and_number_die_cleanly(self):
        for raw, shape in [('"edge string"', "string"), ("42", "number")]:
            with self.subTest(raw=raw):
                outcome, err = self.call_http(502, raw)
                self.assertEqual(outcome, "died")
                self.assertIn("HTTP 502", err)
                self.assertIn(shape, err)

    def test_error_body_object_keeps_message(self):
        outcome, err = self.call_http(403, '{"message": "boom-rate"}')
        self.assertEqual(outcome, "died")
        self.assertIn("boom-rate", err)

    def test_success_body_wrong_shape_dies_naming_shape(self):
        for raw, shape in [
            ('"weird"', "string"),
            ('["weird"]', "array"),
            ("42", "number"),
        ]:
            with self.subTest(raw=raw):
                outcome, err = self.call_http(200, raw)
                self.assertEqual(outcome, "died")
                self.assertIn("expected a JSON object", err)
                self.assertIn(shape, err)

    def test_success_body_not_json_dies_cleanly(self):
        outcome, err = self.call_http(200, "not json")
        self.assertEqual(outcome, "died")
        self.assertIn("not JSON", err)

    def test_success_object_and_expected_array_pass(self):
        result, _ = self.call_http(200, '{"a": 1}')
        self.assertEqual(result, (200, {"a": 1}))
        result, _ = self.call_http(200, '[{"id": 1}]', expect=list)
        self.assertEqual(result, (200, [{"id": 1}]))

    def test_installations_dict_instead_of_list_dies(self):
        client = object.__new__(fp.AppClient)
        client.jwt = "jwt"
        client._installations = None
        with unittest.mock.patch.object(
            fp, "http", return_value=(200, {"installations": []})
        ):
            # Bypass the real http() shape guard to prove the call site
            # asks for a list: the stub ignores expect, so instead assert
            # the real guard fires via http_raw.
            pass
        with unittest.mock.patch.object(
            fp, "http_raw", return_value=(200, '{"installations": []}')
        ):
            with self.assertRaises(SystemExit):
                client.installations()

    def test_installations_string_item_dies(self):
        client = object.__new__(fp.AppClient)
        client.jwt = "jwt"
        client._installations = None
        with unittest.mock.patch.object(
            fp, "http_raw", return_value=(200, '["a-string-item"]')
        ):
            with self.assertRaises(SystemExit):
                client.installations()

    def test_installation_for_tolerates_null_account(self):
        client = object.__new__(fp.AppClient)
        client._installations = [
            {"id": 1, "account": None},
            {"id": 2, "account": {"login": "Developing-Today"}},
        ]
        inst = client.installation_for("developing-today")
        self.assertEqual(inst["id"], 2)

    def test_installations_pages_through_all_pages(self):
        # #7930: installations past page 1 (per_page=100) must be
        # found - the developing-today org sits on page 2 live.
        client = object.__new__(fp.AppClient)
        client.jwt = "jwt"
        client._installations = None
        page1 = [{"id": i, "account": {"login": f"owner-{i}"}} for i in range(100)]
        page2 = [
            {"id": 100, "account": {"login": "developing-today"}},
            {"id": 101, "account": {"login": "developing-today-forks"}},
            {"id": 102, "account": {"login": "owner-102"}},
        ]
        calls = []

        def fake_http(method, path, token, body=None, expect=dict):
            calls.append(path)
            if "page=2" in path:
                return 200, page2
            return 200, page1

        with unittest.mock.patch.object(fp, "http", fake_http):
            insts = client.installations()
        self.assertEqual(len(insts), 103)
        self.assertEqual(len(calls), 2)
        self.assertIn("page=1", calls[0])
        self.assertIn("page=2", calls[1])
        inst = client.installation_for("developing-today")
        self.assertEqual(inst["id"], 100)
        inst = client.installation_for("developing-today-forks")
        self.assertEqual(inst["id"], 101)

    def test_installations_short_first_page_makes_one_call(self):
        client = object.__new__(fp.AppClient)
        client.jwt = "jwt"
        client._installations = None
        calls = []

        def fake_http(method, path, token, body=None, expect=dict):
            calls.append(path)
            return 200, [{"id": 1, "account": {"login": "only-owner"}}]

        with unittest.mock.patch.object(fp, "http", fake_http):
            insts = client.installations()
        self.assertEqual(len(insts), 1)
        self.assertEqual(len(calls), 1)

    def test_installations_exact_multiple_fetches_one_empty_page(self):
        client = object.__new__(fp.AppClient)
        client.jwt = "jwt"
        client._installations = None
        page1 = [{"id": i, "account": {"login": f"o-{i}"}} for i in range(100)]
        calls = []

        def fake_http(method, path, token, body=None, expect=dict):
            calls.append(path)
            if "page=2" in path:
                return 200, []
            return 200, page1

        with unittest.mock.patch.object(fp, "http", fake_http):
            insts = client.installations()
        self.assertEqual(len(insts), 100)
        self.assertEqual(len(calls), 2)

    def test_assert_repo_in_scope_dies_on_entry_without_full_name(self):
        client = object.__new__(fp.AppClient)
        with (
            unittest.mock.patch.object(fp.AppClient, "token_for", return_value="tok"),
            unittest.mock.patch.object(
                fp,
                "http",
                return_value=(
                    200,
                    {"repositories": [{"name": "no-full-name"}], "total_count": 1},
                ),
            ),
        ):
            with self.assertRaises(SystemExit):
                client.assert_repo_in_scope("developing-today/code")

    def test_assert_repo_in_scope_happy_path(self):
        client = object.__new__(fp.AppClient)
        with (
            unittest.mock.patch.object(fp.AppClient, "token_for", return_value="tok"),
            unittest.mock.patch.object(
                fp,
                "http",
                return_value=(
                    200,
                    {
                        "repositories": [{"full_name": "developing-today/code"}],
                        "total_count": 1,
                    },
                ),
            ),
        ):
            client.assert_repo_in_scope("developing-today/code")  # no SystemExit

    def test_assert_repo_in_scope_accepts_mixed_case(self):
        client = object.__new__(fp.AppClient)
        with (
            unittest.mock.patch.object(fp.AppClient, "token_for", return_value="tok"),
            unittest.mock.patch.object(
                fp,
                "http",
                return_value=(
                    200,
                    {
                        "repositories": [{"full_name": "Developing-Today/Code"}],
                        "total_count": 1,
                    },
                ),
            ),
        ):
            client.assert_repo_in_scope("DEVELOPING-TODAY/cOdE")

    def test_assert_repo_in_scope_still_rejects_other_repository(self):
        client = object.__new__(fp.AppClient)
        with (
            unittest.mock.patch.object(fp.AppClient, "token_for", return_value="tok"),
            unittest.mock.patch.object(
                fp,
                "http",
                return_value=(
                    200,
                    {
                        "repositories": [{"full_name": "developing-today/other"}],
                        "total_count": 1,
                    },
                ),
            ),
            unittest.mock.patch("sys.stderr"),
        ):
            with self.assertRaises(SystemExit):
                client.assert_repo_in_scope("DEVELOPING-TODAY/code")

    def test_find_by_exact_title_skips_non_object_items(self):
        def fake_http(method, path, token, payload=None, **kw):
            return 200, {"items": ["bare-string", {"title": "T", "number": 5}]}

        with unittest.mock.patch.object(fp, "http", fake_http):
            hit = fp.find_by_exact_title(_FakeClient(), "developing-today/code", "T")
        self.assertEqual(hit["number"], 5)


class TestPageBounds(unittest.TestCase):
    """#9150 (#6622 rule 2): both App page loops stop at a page bound and
    fail naming the listing instead of following pages forever."""

    def client(self):
        c = fp.AppClient.__new__(fp.AppClient)
        c.jwt = "jwt"
        c._tokens = {}
        c._installations = None
        return c

    def test_installations_stops_at_short_page(self):
        def fake_http(method, path, token, body=None, expect=dict):
            page = int(path.rsplit("page=", 1)[1])
            return 200, [
                {"id": page * 1000 + i} for i in range(100 if page == 1 else 3)
            ]

        with unittest.mock.patch.object(fp, "http", fake_http):
            self.assertEqual(len(self.client().installations()), 103)

    def test_installations_never_short_fails_at_bound(self):
        calls = []

        def fake_http(method, path, token, body=None, expect=dict):
            calls.append(path)
            return 200, [{"id": i} for i in range(100)]

        with (
            unittest.mock.patch.object(fp, "http", fake_http),
            unittest.mock.patch("sys.stderr"),
        ):
            with self.assertRaises(SystemExit):
                self.client().installations()
        self.assertEqual(len(calls), fp.GITHUB_LIST_MAX_PAGES)

    def test_repositories_never_reaching_total_fails_at_bound(self):
        calls = []

        def fake_http(method, path, token, body=None, expect=dict):
            calls.append(path)
            page = int(path.rsplit("page=", 1)[1])
            return 200, {
                "total_count": 10**9,
                "repositories": [{"full_name": f"o/r{page}-{i}"} for i in range(100)],
            }

        c = self.client()
        c.token_for = lambda owner: "tok"
        with (
            unittest.mock.patch.object(fp, "http", fake_http),
            unittest.mock.patch("sys.stderr"),
        ):
            with self.assertRaises(SystemExit):
                c.assert_repo_in_scope("o/missing")
        self.assertEqual(len(calls), fp.GITHUB_LIST_MAX_PAGES)

    def test_repositories_found_on_second_page(self):
        def fake_http(method, path, token, body=None, expect=dict):
            page = int(path.rsplit("page=", 1)[1])
            names = [f"o/r{i}" for i in range(100)] if page == 1 else ["o/target"]
            return 200, {
                "total_count": 101,
                "repositories": [{"full_name": n} for n in names],
            }

        c = self.client()
        c.token_for = lambda owner: "tok"
        with unittest.mock.patch.object(fp, "http", fake_http):
            self.assertIsNone(c.assert_repo_in_scope("o/target"))


class TestApiUrlGuard(unittest.TestCase):
    """#25771: the installation token must never leave the GitHub API host.

    Oracle: `_api_url` / `http_raw` / `cmd_api` reject every absolute or
    authority-carrying path with SystemExit before any request is sent
    or token minted, and a plain relative REST path still resolves to
    API + path unchanged.
    """

    def test_absolute_https_rejected(self):
        with self.assertRaises(SystemExit):
            fp._api_url("https://attacker.example/collect")

    def test_absolute_http_rejected(self):
        with self.assertRaises(SystemExit):
            fp._api_url("http://attacker.example/collect")

    def test_protocol_relative_rejected(self):
        with self.assertRaises(SystemExit):
            fp._api_url("//attacker.example/collect")

    def test_bare_word_rejected(self):
        with self.assertRaises(SystemExit):
            fp._api_url("repos/developing-today/code")

    def test_relative_path_resolves_to_api_base(self):
        self.assertEqual(
            fp._api_url("/repos/developing-today/code"),
            fp.API + "/repos/developing-today/code",
        )

    def test_http_raw_rejects_before_any_request(self):
        with (
            unittest.mock.patch.object(
                fp.urllib.request,
                "urlopen",
                side_effect=AssertionError("request must not be sent"),
            ),
            self.assertRaises(SystemExit),
        ):
            fp.http_raw("GET", "https://attacker.example/collect", "tok")

    def test_cmd_api_rejects_before_token_minted(self):
        args = unittest.mock.Mock()
        args.path = "https://attacker.example/collect"
        args.repo = "developing-today/code"
        args.sops = None
        with (
            unittest.mock.patch.object(
                fp,
                "AppClient",
                side_effect=AssertionError("token must not be minted"),
            ),
            self.assertRaises(SystemExit),
        ):
            fp.cmd_api(args)


class TestTransportTimeout(unittest.TestCase):
    """#11214: the tool has exactly one transport (`http_raw`), and it used
    to block forever on a connection that was accepted and then stalled.

    Oracle: the timeout bound itself. Each case starts a local socket server
    that stalls, calls the real `http_raw` with a short
    REQUEST_TIMEOUT_SECONDS, and asserts it dies within ~2x that bound with
    a diagnostic naming the method and URL. On the pre-fix code these hang
    (or, for the read-phase case, escape as a bare traceback), so the bound
    is what fails, not just the message text.
    """

    def stall_server(self, send_headers: bool) -> str:
        """Start a server that accepts one connection and never finishes it.

        send_headers=True announces a body it never sends (read-phase stall).
        send_headers=False accepts and says nothing (response-phase stall).
        """
        srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        srv.bind(("127.0.0.1", 0))
        srv.listen(1)
        self.addCleanup(srv.close)
        accept_blocker = threading.Event()

        def serve():
            try:
                conn, _ = srv.accept()
            except OSError:
                return
            try:
                conn.recv(65536)
                if send_headers:
                    conn.sendall(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n")
                accept_blocker.wait(30)
            except OSError:
                pass
            finally:
                conn.close()

        t = threading.Thread(target=serve, daemon=True)
        t.start()
        self.addCleanup(accept_blocker.set)
        return f"http://127.0.0.1:{srv.getsockname()[1]}/stall"

    def assert_dies_within_bound(self, url: str):
        """Oracle: the bound. `http_raw` runs in a thread; if it is still
        alive past the bound it blocks forever (pre-fix behaviour) or hangs
        inside resp.read(), and the join assertion is what fails."""
        timeout = 0.5
        bound = 2 * timeout + 1
        outcome = {}
        err = io.StringIO()

        base, _, rest = url.rpartition("/stall")
        path = "/stall"

        def call():
            try:
                outcome["result"] = fp.http_raw("GET", path, "tok")
            except SystemExit as exc:
                outcome["exit"] = exc.code
            except BaseException as exc:  # pre-fix: a bare TimeoutError
                outcome["raised"] = exc

        with (
            # create=True so the pre-fix module (no such constant) fails on
            # the bound below, not on the patch itself.
            unittest.mock.patch.object(
                fp, "REQUEST_TIMEOUT_SECONDS", timeout, create=True
            ),
            unittest.mock.patch.object(fp, "API", base),
            unittest.mock.patch("sys.stderr", err),
        ):
            started = time.monotonic()
            worker = threading.Thread(target=call, daemon=True)
            worker.start()
            worker.join(bound)
            elapsed = time.monotonic() - started
        self.assertFalse(
            worker.is_alive(),
            f"http_raw was still blocked after {bound:.1f}s against a stalling server",
        )
        self.assertNotIn(
            "raised",
            outcome,
            f"http_raw escaped as a traceback: {outcome.get('raised')!r}",
        )
        self.assertEqual(outcome.get("exit"), 1)
        self.assertLess(elapsed, bound)
        message = err.getvalue()
        self.assertIn("GET", message)
        self.assertIn(url, message)
        self.assertIn("timed out", message)
        self.assertNotIn("Traceback", message)

    def test_stalled_response_phase_dies_naming_method_and_url(self):
        self.assert_dies_within_bound(self.stall_server(send_headers=False))

    def test_stalled_body_read_dies_naming_method_and_url(self):
        self.assert_dies_within_bound(self.stall_server(send_headers=True))


if __name__ == "__main__":
    unittest.main()


class _CloseArgs:
    def __init__(self, issue, dry_run=False):
        self.sops = None
        self.repo = "developing-today/code"
        self.issue = issue
        self.dry_run = dry_run
        self.pace = 0


class _FakeCloseClient:
    def assert_repo_in_scope(self, repo):
        return None

    def token_for(self, owner):
        return "test-token"


class TestCmdClosePullRequestGuard(unittest.TestCase):
    """cmd_close must never close a pull request (#6900): the issues API
    returns PRs as issues, so a PR-shaped GET payload (carrying a
    `pull_request` key) must be refused before any PATCH — including
    under --dry-run — while an issue-shaped payload still closes and
    verifies."""

    def setUp(self):
        self.tmp = tempfile.NamedTemporaryFile("w", suffix=".tsv", delete=False)
        self.tmp.close()
        self.old_env = os.environ.get("FLEET_PAPERWORK_LEDGER")
        os.environ["FLEET_PAPERWORK_LEDGER"] = self.tmp.name

    def tearDown(self):
        try:
            os.unlink(self.tmp.name)
        except FileNotFoundError:
            pass
        if self.old_env is None:
            os.environ.pop("FLEET_PAPERWORK_LEDGER", None)
        else:
            os.environ["FLEET_PAPERWORK_LEDGER"] = self.old_env

    def run_close(self, item, dry_run=False):
        calls = []
        state = dict(item)

        def fake_http(method, path, token, payload=None):
            calls.append(method)
            if method == "PATCH":
                state["state"] = payload["state"]
                return 200, dict(state)
            return 200, dict(state)

        args = _CloseArgs(state["number"], dry_run=dry_run)
        with (
            unittest.mock.patch.object(
                fp, "AppClient", lambda sops: _FakeCloseClient()
            ),
            unittest.mock.patch.object(fp, "http", fake_http),
        ):
            result = fp.cmd_close(args)
        return result, calls, state

    def test_pr_payload_is_refused_before_any_patch(self):
        pr = {
            "number": 4242,
            "state": "open",
            "title": "a live pull request",
            "pull_request": {"url": "https://api.github.com/x/pulls/4242"},
        }
        calls = []
        state = dict(pr)

        def fake_http(method, path, token, payload=None):
            calls.append(method)
            return 200, dict(state)

        with (
            unittest.mock.patch.object(
                fp, "AppClient", lambda sops: _FakeCloseClient()
            ),
            unittest.mock.patch.object(fp, "http", fake_http),
        ):
            with self.assertRaises(SystemExit):
                fp.cmd_close(_CloseArgs(4242))
        self.assertNotIn("PATCH", calls)
        self.assertEqual(state["state"], "open")

    def test_pr_payload_is_refused_under_dry_run(self):
        pr = {
            "number": 4243,
            "state": "open",
            "title": "a live pull request",
            "pull_request": {"url": "https://api.github.com/x/pulls/4243"},
        }
        calls = []
        state = dict(pr)

        def fake_http(method, path, token, payload=None):
            calls.append(method)
            return 200, dict(state)

        args = _CloseArgs(4243, dry_run=True)
        with (
            unittest.mock.patch.object(
                fp, "AppClient", lambda sops: _FakeCloseClient()
            ),
            unittest.mock.patch.object(fp, "http", fake_http),
        ):
            with self.assertRaises(SystemExit):
                fp.cmd_close(args)
        self.assertNotIn("PATCH", calls)

    def test_issue_payload_still_closes_and_verifies(self):
        issue = {"number": 4244, "state": "open", "title": "a real issue"}
        result, calls, state = self.run_close(issue)
        self.assertEqual(result, 0)
        self.assertIn("PATCH", calls)
        self.assertEqual(state["state"], "closed")
