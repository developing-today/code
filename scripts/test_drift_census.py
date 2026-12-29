#!/usr/bin/env python3
"""Tests for drift-census.py (#14134 slice U1).

Oracle: design of record
doc/2026-11-24T06-25-30Z_design_auto-update-system/ section 4 — the state
vocabulary (converged / pending / held / drifted), lag reporting, silence
when converged, and the read-only rule. Run:
  python3 -m unittest scripts.test_drift_census
(or execute this file directly).
"""

import contextlib
import importlib.util
import io
import json
import os
import pathlib
import re
import tempfile
import unittest
from datetime import datetime, timedelta, timezone
from unittest.mock import patch

HERE = pathlib.Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location("drift_census", HERE / "drift-census.py")
census = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(census)

_snapshot_spec = importlib.util.spec_from_file_location(
    "drift_census_snapshot", HERE / "fleet" / "drift-census-snapshot.py"
)
snapshot = importlib.util.module_from_spec(_snapshot_spec)
_snapshot_spec.loader.exec_module(snapshot)

NOW = datetime(2026, 11, 24, 12, 0, tzinfo=timezone.utc)
WINDOW = 24 * 60 * 60


def cf_fixture(workers, main_rev="aaa111"):
    return {"cloudflare": {"main_rev": main_rev, "workers": workers}}


class ClassifyTests(unittest.TestCase):
    def test_equal_pin_and_running_is_converged(self):
        row = census.classify(
            pinned="a1", running="a1", lag_s=0, window_s=WINDOW, overrides=[], held=[]
        )
        self.assertEqual(row.state, "converged")

    def test_behind_inside_window_is_pending(self):
        row = census.classify(
            pinned="a2", running="a1", lag_s=60, window_s=WINDOW, overrides=[], held=[]
        )
        self.assertEqual(row.state, "pending")

    def test_behind_beyond_window_is_drifted_with_reason(self):
        row = census.classify(
            pinned="a2",
            running="a1",
            lag_s=WINDOW + 1,
            window_s=WINDOW,
            overrides=[],
            held=[],
        )
        self.assertEqual(row.state, "drifted")
        self.assertIn("beyond", row.reason)

    def test_override_or_held_update_is_held_not_drift(self):
        row = census.classify(
            pinned="a2",
            running="a1",
            lag_s=WINDOW * 9,
            window_s=WINDOW,
            overrides=["pin until fix"],
            held=[],
        )
        self.assertEqual(row.state, "held")
        row = census.classify(
            pinned="a2",
            running="a1",
            lag_s=None,
            window_s=WINDOW,
            overrides=[],
            held=["update 42"],
        )
        self.assertEqual(row.state, "held")

    def test_unreadable_running_is_never_assumed_converged(self):
        row = census.classify(
            pinned="a2",
            running="unreadable",
            lag_s=None,
            window_s=WINDOW,
            overrides=[],
            held=[],
        )
        self.assertEqual(row.state, "drifted")
        self.assertIn("unreadable", row.reason)


class SummaryTests(unittest.TestCase):
    def test_fully_converged_run_is_silent(self):
        rows = [census.evaluate("cloudflare", "w1", "a1", "a1", 0, WINDOW, [], [])]
        report = census.summary(rows)
        self.assertTrue(report["silent"])
        self.assertEqual(report["needs_you"], [])

    def test_held_or_drifted_row_produces_a_needs_you_entry(self):
        rows = [
            census.evaluate("cloudflare", "w1", "a1", "a1", 0, WINDOW, [], []),
            census.evaluate(
                "sandbox", "restic", "0.20.0", "0.19.0", None, WINDOW, [], []
            ),
        ]
        report = census.summary(rows)
        self.assertFalse(report["silent"])
        self.assertEqual(report["needs_you"], ["restic"])


class CloudflareLagTests(unittest.TestCase):
    """Oracle: §4 lag is running-revision age, independently per Worker.

    A fresh main commit must never hide an old or unobservable deployment.
    """

    def test_each_worker_uses_its_running_commit_age_not_fresh_main(self):
        ages = {"main": 60, "old": WINDOW * 8, "recent": 120}

        def git_timestamp(argv, **kwargs):
            age = ages.get(argv[-1])
            return str(int(NOW.timestamp()) - age) if age is not None else None

        snapshot = {
            "main_rev": "main",
            "workers": {
                "old-worker": "old",
                "recent-worker": "recent",
                "unknown-worker": "missing",
                "equal-worker": "main",
            },
        }
        with patch.object(census, "_run", side_effect=git_timestamp) as probe:
            rows = census.collect_cloudflare(HERE.parent, NOW, snapshot, WINDOW)
        by_name = {row.service: row for row in rows}
        self.assertEqual(by_name["old-worker"].lag_s, WINDOW * 8)
        self.assertEqual(by_name["old-worker"].state, "drifted")
        self.assertEqual(by_name["recent-worker"].lag_s, 120)
        self.assertEqual(by_name["recent-worker"].state, "pending")
        self.assertIsNone(by_name["unknown-worker"].lag_s)
        self.assertEqual(by_name["unknown-worker"].state, "drifted")
        self.assertEqual(by_name["equal-worker"].state, "converged")
        self.assertIsNone(by_name["equal-worker"].lag_s)
        self.assertEqual(
            {call.args[0][-1] for call in probe.call_args_list},
            {"old", "recent", "missing"},
        )
        report = census.summary(rows)
        self.assertFalse(report["silent"])
        self.assertEqual(set(report["needs_you"]), {"old-worker", "unknown-worker"})


class CloudflareLiveSnapshotTests(unittest.TestCase):
    """The scheduled census reads live Cloudflare deployment metadata."""

    def test_cli_rejects_duplicate_options_before_file_or_network_io(self):
        """The oracle is the CLI contract: each declared option occurs once."""
        with tempfile.TemporaryDirectory() as directory:
            inventory = pathlib.Path(directory) / "workers.json"
            inventory.write_text('{"workers":[{"name":"one","state":"in service"}]}')
            output = pathlib.Path(directory) / "snapshot.json"
            base = [
                "--workers-json",
                str(inventory),
                "--main-rev",
                "a" * 40,
                "--output",
                str(output),
            ]

            for duplicate in ("--workers-json", "--main-rev", "--output"):
                args = base + [
                    duplicate,
                    str(inventory) if duplicate != "--main-rev" else "b" * 40,
                ]
                with self.subTest(option=duplicate):
                    with patch.dict(
                        snapshot.os.environ,
                        {
                            "CLOUDFLARE_ACCOUNT_ID": "0" * 32,
                            "CLOUDFLARE_API_TOKEN": "test-token",
                        },
                    ):
                        with contextlib.redirect_stderr(io.StringIO()) as stderr:
                            with (
                                patch.object(
                                    snapshot.Path, "read_text"
                                ) as read_inventory,
                                patch.object(snapshot, "urlopen") as request,
                            ):
                                with self.assertRaises(SystemExit) as raised:
                                    snapshot.main(args)
                    self.assertEqual(raised.exception.code, 2)
                    self.assertIn(duplicate, stderr.getvalue())
                    read_inventory.assert_not_called()
                    request.assert_not_called()
                    self.assertFalse(output.exists())

    def test_snapshot_rejects_duplicate_in_service_worker_names(self):
        # #24106: a duplicated in-service name must fail closed, not
        # silently overwrite the first probe in observed/diagnostics.
        workers = [
            {"name": "one", "state": "in service"},
            {"name": "one", "state": "in service"},
        ]
        with patch.object(
            snapshot,
            "_active_revision_details",
            return_value=("a" * 40, "diag"),
        ):
            with self.assertRaisesRegex(ValueError, "duplicate in-service"):
                snapshot.observe_workers(
                    workers, "0" * 32, "test-token", diagnostics={}
                )

    def test_snapshot_uses_active_revision_and_keeps_unreadable_workers_visible(self):
        version_id = "12345678-1234-1234-1234-123456789abc"
        requests = []

        def open_api(request, timeout):
            self.assertEqual(timeout, 10)
            self.assertEqual(request.get_header("Authorization"), "Bearer test-token")
            requests.append(request.full_url)
            if "/workers/scripts/one/deployments?" in request.full_url:
                return io.BytesIO(
                    json.dumps(
                        {
                            "success": True,
                            "result": {
                                "deployments": [
                                    {
                                        "versions": [
                                            {
                                                "version_id": version_id,
                                                "percentage": 100,
                                            }
                                        ]
                                    }
                                ]
                            },
                        }
                    ).encode()
                )
            if "/workers/workers/one/versions/" in request.full_url:
                return io.BytesIO(
                    json.dumps(
                        {
                            "success": True,
                            "result": {
                                "annotations": {
                                    "workers/message": f"GHA deploy {'a' * 40}"
                                }
                            },
                        }
                    ).encode()
                )
            if "/workers/scripts/two/deployments?" in request.full_url:
                raise TimeoutError("offline")
            raise AssertionError(
                f"unexpected Cloudflare API request: {request.full_url}"
            )

        workers = [
            {
                "name": "one",
                "state": "in service",
                "address": "https://one.example",
                "lastDeployedCommit": "b" * 40,
            },
            {
                "name": "two",
                "state": "in service",
                "address": "https://two.example",
                "lastDeployedCommit": "c" * 40,
            },
            {
                "name": "not-deployed",
                "state": "not deployed",
                "address": None,
            },
        ]
        with patch.object(snapshot, "urlopen", side_effect=open_api):
            observed = snapshot.observe_workers(workers, "0" * 32, "test-token")
        self.assertEqual(observed, {"one": "a" * 40, "two": "unreadable"})
        self.assertEqual(len(requests), 3)

    def test_snapshot_resolves_gha_tag_from_metadata_when_message_has_no_full_sha(self):
        version_id = "12345678-1234-1234-1234-123456789abc"
        sha = "a" * 40

        def open_api(request, timeout):
            if "/workers/scripts/tagged/deployments?" in request.full_url:
                return io.BytesIO(
                    json.dumps(
                        {
                            "success": True,
                            "result": {
                                "deployments": [
                                    {
                                        "versions": [
                                            {
                                                "version_id": version_id,
                                                "percentage": 100,
                                            }
                                        ]
                                    }
                                ]
                            },
                        }
                    ).encode()
                )
            if "/workers/workers/tagged/versions/" in request.full_url:
                return io.BytesIO(
                    json.dumps(
                        {
                            "success": True,
                            "result": {
                                "metadata": {
                                    "annotations": {"workers/tag": f"gha-{sha[:12]}"}
                                }
                            },
                        }
                    ).encode()
                )
            raise AssertionError(
                f"unexpected Cloudflare API request: {request.full_url}"
            )

        resolved = type("Completed", (), {"returncode": 0, "stdout": sha + "\n"})()
        with (
            patch.object(snapshot, "urlopen", side_effect=open_api),
            patch("subprocess.run", return_value=resolved) as run,
        ):
            observed = snapshot.observe_workers(
                [{"name": "tagged", "state": "in service"}],
                "0" * 32,
                "test-token",
            )
        run.assert_called_once()
        self.assertTrue(run.call_args.args[0][-1].startswith(sha[:12]))
        self.assertEqual(observed, {"tagged": sha})

    def test_snapshot_keeps_unresolvable_git_tag_unreadable(self):
        failed = type("Failed", (), {"returncode": 1, "stdout": ""})()
        with patch("subprocess.run", return_value=failed):
            self.assertIsNone(snapshot._git_tag_revision("git-aaaaaaaaaaaa"))
        self.assertIsNone(snapshot._git_tag_revision("release-aaaaaaaaaaaa"))

    def test_git_tag_revision_scrubs_leaked_git_redirection_env(self):
        # #24249: leaked GIT_DIR etc. must not retarget the proof at a decoy.
        sha = "a" * 40
        resolved = type("Resolved", (), {"returncode": 0, "stdout": sha + "\n"})()
        leaked = {name: "/decoy" for name in snapshot.GIT_REDIRECTION_VARS}
        with (
            patch.dict(os.environ, {**leaked, "DD_KEEP": "1"}),
            patch("subprocess.run", return_value=resolved) as run,
        ):
            self.assertEqual(snapshot._git_tag_revision("git-" + "a" * 12), sha)
        env = run.call_args.kwargs["env"]
        for name in snapshot.GIT_REDIRECTION_VARS:
            self.assertNotIn(name, env)
        self.assertEqual(env.get("DD_KEEP"), "1")

    def test_unreadable_revision_diagnostics_expose_shape_without_values(self):
        version_id = "12345678-1234-1234-1234-123456789abc"
        message_secret = "deploy-secret-value-should-not-leak"
        tag_secret = "gha-aaaaaaaaaaaa"
        token_secret = "private-token-value-should-not-leak"

        def open_api(request, timeout):
            if "/workers/scripts/decision-events/deployments?" in request.full_url:
                return io.BytesIO(
                    json.dumps(
                        {
                            "success": True,
                            "result": {
                                "deployments": [
                                    {
                                        "versions": [
                                            {
                                                "version_id": version_id,
                                                "percentage": 100,
                                            }
                                        ]
                                    }
                                ]
                            },
                        }
                    ).encode()
                )
            if "/workers/workers/decision-events/versions/" in request.full_url:
                return io.BytesIO(
                    json.dumps(
                        {
                            "success": True,
                            "result": {
                                "annotations": {
                                    "workers/message": message_secret,
                                    "workers/tag": tag_secret,
                                    "private/key": token_secret,
                                },
                                "metadata": {
                                    "annotations": {"workers/tag": "git-short"}
                                },
                            },
                        }
                    ).encode()
                )
            raise AssertionError(
                f"unexpected Cloudflare API request: {request.full_url}"
            )

        diagnostics = {}
        worker = [{"name": "decision-events", "state": "in service"}]
        with patch.object(snapshot, "urlopen", side_effect=open_api):
            observed = snapshot.observe_workers(
                worker, "0" * 32, "test-token", diagnostics=diagnostics
            )

        self.assertEqual(observed, {"decision-events": "unreadable"})
        diagnostic = diagnostics["decision-events"]
        self.assertIn("annotations=top-level+metadata", diagnostic)
        self.assertIn("message=present-non-sha", diagnostic)
        self.assertIn("tag=gha-12-hex+malformed-known-prefix", diagnostic)
        self.assertNotIn(message_secret, diagnostic)
        self.assertNotIn(tag_secret, diagnostic)
        self.assertNotIn(token_secret, diagnostic)
        self.assertNotIn("private/key", diagnostic)

        with tempfile.TemporaryDirectory() as directory:
            inventory = pathlib.Path(directory) / "workers.json"
            inventory.write_text(json.dumps({"workers": worker}))
            output = pathlib.Path(directory) / "snapshot.json"
            with (
                patch.dict(
                    snapshot.os.environ,
                    {
                        "CLOUDFLARE_ACCOUNT_ID": "0" * 32,
                        "CLOUDFLARE_API_TOKEN": "test-token",
                    },
                ),
                patch.object(snapshot, "urlopen", side_effect=open_api),
                contextlib.redirect_stdout(io.StringIO()) as stdout,
            ):
                self.assertEqual(
                    snapshot.main(
                        [
                            "--workers-json",
                            str(inventory),
                            "--main-rev",
                            "a" * 40,
                            "--output",
                            str(output),
                        ]
                    ),
                    0,
                )
            log = stdout.getvalue()
            self.assertIn("unreadable metadata: decision-events:", log)
            self.assertIn("tag=gha-12-hex+malformed-known-prefix", log)
            self.assertNotIn(message_secret, log)
            self.assertNotIn(tag_secret, log)
            self.assertNotIn(token_secret, log)
            self.assertNotIn("private/key", log)
            self.assertNotIn("diagnostics", output.read_text())

    def test_snapshot_does_not_guess_from_split_deployment(self):
        workers = [
            {
                "name": "split",
                "state": "in service",
                "address": "https://split.example",
            }
        ]

        def open_api(request, timeout):
            self.assertIn("/workers/scripts/split/deployments?", request.full_url)
            return io.BytesIO(
                json.dumps(
                    {
                        "success": True,
                        "result": {
                            "deployments": [
                                {
                                    "versions": [
                                        {"version_id": "v1", "percentage": 50},
                                        {"version_id": "v2", "percentage": 50},
                                    ]
                                }
                            ]
                        },
                    }
                ).encode()
            )

        with patch.object(snapshot, "urlopen", side_effect=open_api) as request:
            observed = snapshot.observe_workers(workers, "0" * 32, "test-token")
        request.assert_called_once()
        self.assertEqual(observed, {"split": "unreadable"})


class BuildTests(unittest.TestCase):
    def test_cloudflare_drift_is_reported_then_returns_to_converged(self):
        root = HERE.parent
        behind = cf_fixture({"pm-aggregator": "old111"})
        report = census.build(["cloudflare"], root, behind, NOW, WINDOW)
        row = report["rows"][0]
        self.assertEqual(
            row["state"], "drifted", "pin not resolvable in this checkout: lag unknown"
        )
        report = census.build(
            ["cloudflare"], root, cf_fixture({"pm-aggregator": "aaa111"}), NOW, WINDOW
        )
        self.assertEqual(report["rows"][0]["state"], "converged")
        self.assertTrue(report["silent"])


class VendorExceptionTests(unittest.TestCase):
    """U7 update exceptions are owned, read-only, and report version lag."""

    def test_exception_manifest_names_owned_read_only_vendor_probes(self):
        exceptions = census.load_vendor_exceptions(HERE.parent)
        by_name = {entry["service"]: entry for entry in exceptions}
        self.assertEqual(set(by_name), {"claude", "codex", "codebase-memory-mcp"})
        for name in ("claude", "codex"):
            entry = by_name[name]
            self.assertTrue(entry["owner"])
            self.assertTrue(entry["reason"])
            self.assertEqual(entry["update_channel"], "vendor-self-update")
            self.assertIs(entry["force_converge"], False)
            self.assertIsInstance(entry["installed_probe"], list)
            self.assertEqual(entry["latest_probe"]["kind"], "npm-registry")
            self.assertTrue(entry["latest_probe"]["package"])
        cbm = by_name["codebase-memory-mcp"]
        self.assertTrue(cbm["owner"])
        self.assertEqual(cbm["update_channel"], "npm-npx-cache")
        self.assertEqual(
            cbm["installed_probe"],
            {"kind": "npm-cache-package", "package": "codebase-memory-mcp"},
        )
        self.assertIs(cbm["force_converge"], False)

    def test_npx_cache_probe_reads_one_unambiguous_package_version(self):
        with tempfile.TemporaryDirectory() as tmp:
            cache = pathlib.Path(tmp)
            manifest = (
                cache
                / "_npx"
                / "abc"
                / "node_modules"
                / "codebase-memory-mcp"
                / "package.json"
            )
            manifest.parent.mkdir(parents=True)
            manifest.write_text(
                json.dumps({"name": "codebase-memory-mcp", "version": "0.12.1"})
            )
            self.assertEqual(
                census._npm_cache_package_version("codebase-memory-mcp", cache),
                "0.12.1",
            )
            other = (
                cache
                / "_npx"
                / "def"
                / "node_modules"
                / "codebase-memory-mcp"
                / "package.json"
            )
            other.parent.mkdir(parents=True)
            other.write_text(
                json.dumps({"name": "codebase-memory-mcp", "version": "0.12.0"})
            )
            self.assertIsNone(
                census._npm_cache_package_version("codebase-memory-mcp", cache)
            )

    def test_codebase_memory_exception_reports_npm_version_lag(self):
        fixture = {
            "laptop": {"pinned": "system-1", "running": "system-1", "lag_s": 0},
            "vendor_versions": {
                "claude": {"installed": "2.1.334", "latest": "2.1.334"},
                "codex": {"installed": "0.173.0", "latest": "0.173.0"},
                "codebase-memory-mcp": {"installed": "0.12.0", "latest": "0.12.1"},
            },
        }
        report = census.build(["laptop"], HERE.parent, fixture, NOW, WINDOW)
        rows = {row["service"]: row for row in report["rows"]}
        self.assertEqual(rows["codebase-memory-mcp"]["running"], "0.12.0")
        self.assertEqual(rows["codebase-memory-mcp"]["pinned"], "0.12.1")
        self.assertEqual(rows["codebase-memory-mcp"]["state"], "drifted")
        self.assertIn(
            "no forced convergence", rows["codebase-memory-mcp"]["reason"].lower()
        )
        self.assertIn("codebase-memory-mcp", report["needs_you"])

    def test_laptop_census_reports_vendor_version_lag_without_forcing_convergence(self):
        fixture = {
            "laptop": {"pinned": "system-1", "running": "system-1", "lag_s": 0},
            "vendor_versions": {
                "claude": {"installed": "2.1.306 (Claude Code)", "latest": "2.1.334"},
                "codex": {"installed": "codex-cli 0.163.0", "latest": "0.173.0"},
                "codebase-memory-mcp": {"installed": "0.12.1", "latest": "0.12.1"},
            },
        }
        report = census.build(["laptop"], HERE.parent, fixture, NOW, WINDOW)
        rows = {row["service"]: row for row in report["rows"]}
        for name, installed, latest in (
            ("claude", "2.1.306", "2.1.334"),
            ("codex", "0.163.0", "0.173.0"),
        ):
            self.assertEqual(rows[name]["pinned"], latest)
            self.assertEqual(rows[name]["running"], installed)
            self.assertEqual(rows[name]["state"], "drifted")
            self.assertIn("no forced convergence", rows[name]["reason"].lower())
            self.assertIn(name, report["needs_you"])

    def test_current_vendor_versions_keep_the_census_silent(self):
        fixture = {
            "laptop": {"pinned": "system-1", "running": "system-1", "lag_s": 0},
            "vendor_versions": {
                "claude": {"installed": "2.1.334 (Claude Code)", "latest": "2.1.334"},
                "codex": {"installed": "codex-cli 0.173.0", "latest": "0.173.0"},
                "codebase-memory-mcp": {"installed": "0.12.1", "latest": "0.12.1"},
            },
        }
        report = census.build(["laptop"], HERE.parent, fixture, NOW, WINDOW)
        rows = {row["service"]: row for row in report["rows"]}
        self.assertEqual(rows["claude"]["state"], "converged")
        self.assertEqual(rows["codex"]["state"], "converged")
        self.assertTrue(report["silent"])

    def test_no_cloudflare_snapshot_reports_no_rows(self):
        report = census.build(["cloudflare"], HERE.parent, None, NOW, WINDOW)
        self.assertEqual(report["total"], 0)
        self.assertTrue(report["silent"])

    def test_text_render_names_each_row_and_the_verdict(self):
        report = census.build(
            ["cloudflare"], HERE.parent, cf_fixture({"w": "aaa111"}), NOW, WINDOW
        )
        text = census.render_text(report)
        self.assertIn("cloudflare/w: converged", text)
        self.assertIn("converged — nothing needs you", text)


class LaptopLagTests(unittest.TestCase):
    """§4 lag age is the running generation's age, not the pin commit's age.

    A laptop that has not rebuilt for days used to report `pending` for a
    fresh 24h window every time main received a commit, so it never filed
    drift. The oracle is the design's own 2026-11-24 census table, which
    reported the generation age (~23.5h) as the lag.
    """

    def _collect(self, activation_age_s, pinned, running):
        root = HERE.parent
        with tempfile.TemporaryDirectory() as tmp:
            active = pathlib.Path(tmp) / "current-system"
            active.symlink_to(pathlib.Path(tmp) / "generation")
            activated = NOW.timestamp() - activation_age_s
            os.utime(active, ns=(int(activated * 1e9),) * 2, follow_symlinks=False)

            original_run = census._run
            original_lag = census._lag_since
            original_vendor = census.collect_vendor_exceptions
            original_system = census.RUNNING_SYSTEM

            def fake_run(argv, timeout_s=30):
                if argv[:3] == ["git", "-C", str(root)] and "rev-parse" in argv:
                    return pinned
                if argv[:2] == ["nixos-version", "--json"]:
                    return json.dumps({"configurationRevision": running})
                return None

            census._run = fake_run
            # The old pin-commit-age path must not decide the laptop row.
            census._lag_since = lambda *args, **kwargs: 225
            census.collect_vendor_exceptions = lambda *args, **kwargs: []
            census.RUNNING_SYSTEM = active
            try:
                return census.collect_laptop(root, NOW, WINDOW)[0]
            finally:
                census._run = original_run
                census._lag_since = original_lag
                census.collect_vendor_exceptions = original_vendor
                census.RUNNING_SYSTEM = original_system

    def test_stale_generation_reports_its_own_age_and_drifts(self):
        row = self._collect(
            8 * 24 * 60 * 60, pinned="pincommitabc123", running="runcommitdef456"
        )
        self.assertEqual(row.service, "system-generation")
        self.assertEqual(row.lag_s, 8 * 24 * 60 * 60)
        self.assertEqual(row.state, "drifted")
        self.assertIn("beyond", row.reason)

    def test_fresh_rebuild_inside_the_window_stays_pending(self):
        row = self._collect(5 * 60, pinned="pincommitabc123", running="runcommitdef456")
        self.assertEqual(row.lag_s, 5 * 60)
        self.assertEqual(row.state, "pending")


class ReadOnlyTests(unittest.TestCase):
    """§4: the census never fixes. The module has no write path."""

    FORBIDDEN = (
        r"\bwrite_text\b",
        r"\bwrite_bytes\b",
        r"open\([^)]*['\"][wa]",
        r"\bos\.system\b",
        r"shell\s*=\s*True",
        r"\bunlink\b",
        r"\brename\(",
        r"\bshutil\.rmtree\b",
        r"systemctl\b(?!.*\bshow\b)",
        r"\bnixos-rebuild\b",
        r"\bwrangler\s+(deploy|publish)\b",
        r"\bgit\s+(push|reset|checkout|commit|fetch)\b",
    )

    def test_source_has_no_mutating_call(self):
        source = (HERE / "drift-census.py").read_text()
        for pattern in self.FORBIDDEN:
            self.assertIsNone(re.search(pattern, source), pattern)

    def test_subprocess_is_only_used_through_the_read_helper(self):
        source = (HERE / "drift-census.py").read_text()
        self.assertEqual(source.count("subprocess.run("), 1)


class ArgumentContractTests(unittest.TestCase):
    def test_abbreviated_options_are_rejected(self):
        # argparse accepts --pla as --plane unless allow_abbrev is disabled.
        with contextlib.redirect_stderr(io.StringIO()):
            with self.assertRaises(SystemExit) as raised:
                census.main(
                    [
                        "--pla",
                        "laptop",
                        "--fixture",
                        str(HERE / "fixture-that-does-not-exist.json"),
                    ]
                )
        self.assertEqual(raised.exception.code, 2)


class SandboxVersionArgvTests(unittest.TestCase):
    """#21329: probe argv is per-binary; restic rejects --version."""

    EXPECTED = {
        "fleet": ["version"],
        "tailscale": ["--version"],
        "bws": ["--version"],
        "op": ["--version"],
        "restic": ["version"],
    }

    def test_every_sandbox_binary_has_an_explicit_argv(self):
        self.assertEqual(set(census.SANDBOX_VERSION_ARGS), set(census.SANDBOX_BINARIES))
        self.assertEqual(set(self.EXPECTED), set(census.SANDBOX_BINARIES))
        for name in census.SANDBOX_BINARIES:
            argv = census.sandbox_version_argv(name)
            self.assertTrue(argv[0].endswith(name), argv)
            self.assertEqual(argv[1:], self.EXPECTED[name], name)

    def test_probe_uses_the_installed_binary_resolved_from_path(self):
        with patch.object(
            census.shutil, "which", return_value="/home/hatch/tools/bin/fleet"
        ) as which:
            argv = census.sandbox_version_argv("fleet")
        which.assert_called_once_with("fleet")
        self.assertEqual(argv, ["/home/hatch/tools/bin/fleet", "version"])

    def test_collect_sandbox_probes_restic_with_version_subcommand(self):
        seen = []
        original_run, original_pins = census._run, census.sandbox_pins
        try:
            census.sandbox_pins = lambda root: {
                n: "0.19.1" for n in census.SANDBOX_BINARIES
            }

            def fake_run(argv, timeout_s=30):
                seen.append(argv)
                return (
                    "restic 0.19.1 compiled with go"
                    if argv[1:] == ["version"]
                    else "tool 0.19.1"
                )

            census._run = fake_run
            rows = census.collect_sandbox(HERE.parent, WINDOW)
        finally:
            census._run, census.sandbox_pins = original_run, original_pins
        self.assertEqual(
            [a[1:] for a in seen], [self.EXPECTED[n] for n in census.SANDBOX_BINARIES]
        )
        restic = [r for r in rows if r.service == "restic"][0]
        self.assertEqual(restic.running, "0.19.1")
        self.assertNotEqual(restic.reason, "running version unreadable")

    def test_sandbox_plane_uses_fixture_without_probing_seat_binaries(self):
        """Oracle: design §4 states and needs_you visibility for seat observations."""
        fixture = {
            "sandbox": {
                "fleet": {"pinned": "0.1.0", "running": "0.1.0", "lag_s": 0},
                "tailscale": {
                    "pinned": "1.80.0",
                    "running": "1.78.0",
                    "lag_s": WINDOW + 1,
                },
                "bws": {
                    "pinned": "0.4.0",
                    "running": "0.4.0",
                    "held": ["credentials migration window"],
                },
                "restic": {
                    "pinned": "0.19.1",
                    "running": "0.19.0",
                    "lag_s": 60,
                },
                # op has no intended pin, but its observed version remains useful.
                "op": {"pinned": "unreadable", "running": "2.41.0"},
            }
        }
        with tempfile.TemporaryDirectory() as tmp:
            fixture_path = pathlib.Path(tmp) / "observations.json"
            fixture_path.write_text(json.dumps(fixture))
            output = io.StringIO()
            with patch.object(
                census,
                "_run",
                side_effect=AssertionError("sandbox fixture must not probe binaries"),
            ):
                with contextlib.redirect_stdout(output):
                    rc = census.main(
                        [
                            "--plane",
                            "sandbox",
                            "--fixture",
                            str(fixture_path),
                            "--format",
                            "json",
                            "--root",
                            tmp,
                        ]
                    )
        self.assertEqual(rc, 0)
        report = json.loads(output.getvalue())
        rows = {row["service"]: row for row in report["rows"]}
        self.assertEqual(set(rows), set(census.SANDBOX_BINARIES))
        self.assertEqual(rows["fleet"]["state"], "converged")
        self.assertEqual(rows["tailscale"]["state"], "drifted")
        self.assertEqual(rows["bws"]["state"], "held")
        self.assertEqual(rows["restic"]["state"], "pending")
        self.assertEqual(rows["op"]["state"], "drifted")
        self.assertEqual(rows["op"]["pinned"], "unreadable")
        self.assertEqual(rows["op"]["running"], "2.41.0")
        self.assertEqual(
            report["counts"],
            {"converged": 1, "pending": 1, "held": 1, "drifted": 2},
        )
        self.assertEqual(report["needs_you"], ["tailscale", "bws", "op"])

    def test_sandbox_fixture_omissions_are_unreadable_without_live_fallback(self):
        """Oracle: absent observations are visible as drift, never host-derived."""
        with patch.object(
            census,
            "_run",
            side_effect=AssertionError("fixture mode must not probe binaries"),
        ):
            rows = census.collect_sandbox(
                HERE.parent,
                WINDOW,
                {"laptop": {"pinned": "a1", "running": "a1"}},
            )
        by_service = {row.service: row for row in rows}
        self.assertEqual(set(by_service), set(census.SANDBOX_BINARIES))
        self.assertEqual(by_service["op"].pinned, "unreadable")
        self.assertEqual(by_service["op"].running, "unreadable")
        self.assertEqual(by_service["op"].state, "drifted")

    def test_fleet_pin_and_running_probe_both_use_source_revision(self):
        full_revision = "0123456789abcdef0123456789abcdef01234567"
        self.assertEqual(
            census.sandbox_running_version(
                "fleet",
                f"fleet 0.1.0\nDerived version: 0.1.0+{full_revision[:7]}\nSource rev: {full_revision}\n",
            ),
            "0123456",
        )
        self.assertEqual(
            census.sandbox_running_version("fleet", "fleet 0.1.0"), "unreadable"
        )
        row = census.evaluate(
            "sandbox", "fleet", "0123456", "0123456", None, WINDOW, [], []
        )
        self.assertEqual(row.state, "converged")

    def test_fleet_pin_extracts_release_revision_from_bootstrap(self):
        with tempfile.TemporaryDirectory() as tmp:
            bootstrap = pathlib.Path(tmp) / "scripts" / "muse" / "bootstrap.sh"
            bootstrap.parent.mkdir(parents=True)
            bootstrap.write_text(
                'FLEET_URL="${FLEET_URL:-https://github.com/developing-today/code/releases/download/fleet-static-abc1234/fleet-x86_64-linux-musl}"\n'
                'BWS_URL="https://example.test/bws-v2.1.0.zip"\n'
            )
            self.assertEqual(census.sandbox_pins(pathlib.Path(tmp))["fleet"], "abc1234")

    def test_non_fleet_pins_come_from_bootstraps_authoritative_table(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            bootstrap = root / "scripts" / "muse" / "bootstrap.sh"
            bootstrap.parent.mkdir(parents=True)
            bootstrap.write_text(
                'FLEET_URL="${FLEET_URL:-https://github.com/developing-today/code/releases/download/fleet-static-abc1234/fleet-x86_64-linux-musl}"\n'
            )
            rows = [
                "binary\tversion\turl\tsha256\tformat\tversion_args",
                f"tailscale\t1.104.7\thttps://example.test/tailscale.tgz\t{'a' * 64}\ttgz\t--version",
                f"tailscaled\t1.104.7\thttps://example.test/tailscale.tgz\t{'a' * 64}\ttgz\t--version",
                f"bws\t2.1.0\thttps://example.test/bws.zip\t{'b' * 64}\tzip\t--version",
                f"restic\t0.20.0\thttps://example.test/restic.bz2\t{'c' * 64}\tbz2\tversion",
                "op\t-\t-\t-\t-\t--version",
            ]
            (bootstrap.parent / "pinned-binaries.tsv").write_text(
                "# comment ignored by bootstrap\n" + "\n".join(rows) + "\n"
            )

            pins = census.sandbox_pins(root)

        self.assertEqual(
            pins,
            {
                "fleet": "abc1234",
                "tailscale": "1.104.7",
                "bws": "2.1.0",
                "restic": "0.20.0",
            },
        )


class SnapshotBoundaryTests23977(unittest.TestCase):
    """#23977: output write unguarded; observe_workers ValueError
    tracebacked main on a nameless in-service Worker."""

    def _run_main(self, workers, output):
        with tempfile.TemporaryDirectory() as directory:
            inventory = pathlib.Path(directory) / "workers.json"
            inventory.write_text(json.dumps({"workers": workers}))
            with patch.dict(
                snapshot.os.environ,
                {
                    "CLOUDFLARE_ACCOUNT_ID": "0" * 32,
                    "CLOUDFLARE_API_TOKEN": "test-token",
                },
            ):
                with contextlib.redirect_stderr(io.StringIO()) as stderr:
                    with patch.object(snapshot, "urlopen") as request:
                        rc = snapshot.main(
                            [
                                "--workers-json",
                                str(inventory),
                                "--main-rev",
                                "a" * 40,
                                "--output",
                                str(output),
                            ]
                        )
            return rc, stderr.getvalue(), request

    def test_nameless_in_service_worker_named_error_not_traceback(self):
        for worker in (
            {"state": "in service"},
            {"name": "", "state": "in service"},
            {"name": 7, "state": "in service"},
        ):
            with tempfile.TemporaryDirectory() as directory:
                output = pathlib.Path(directory) / "snapshot.json"
                rc, stderr, request = self._run_main([worker], output)
                self.assertEqual(rc, 1, worker)
                self.assertIn("missing its name", stderr)
                request.assert_not_called()
                self.assertFalse(output.exists())

    def test_output_directory_and_missing_parent_named_error(self):
        worker = {"name": "one", "state": "in service"}

        # Probe fails offline -> unreadable, still reaches the write.
        def offline(request, timeout):
            raise TimeoutError("offline")

        with tempfile.TemporaryDirectory() as directory:
            outdir = pathlib.Path(directory) / "outdir"
            outdir.mkdir()
            for output in (outdir, pathlib.Path(directory) / "nope" / "s.json"):
                with tempfile.TemporaryDirectory() as inv_dir:
                    inventory = pathlib.Path(inv_dir) / "workers.json"
                    inventory.write_text(json.dumps({"workers": [worker]}))
                    with patch.dict(
                        snapshot.os.environ,
                        {
                            "CLOUDFLARE_ACCOUNT_ID": "0" * 32,
                            "CLOUDFLARE_API_TOKEN": "test-token",
                        },
                    ):
                        with contextlib.redirect_stderr(io.StringIO()) as stderr:
                            with patch.object(snapshot, "urlopen", side_effect=offline):
                                rc = snapshot.main(
                                    [
                                        "--workers-json",
                                        str(inventory),
                                        "--main-rev",
                                        "a" * 40,
                                        "--output",
                                        str(output),
                                    ]
                                )
                    self.assertEqual(rc, 1, output)
                    self.assertIn("cannot write snapshot output", stderr.getvalue())


if __name__ == "__main__":
    unittest.main()
