#!/usr/bin/env python3
"""Contract + fixture tests for the fail-closed Cloudflare version release.

Oracle: U6 / design #14134 §3.4 — keep the currently serving version at
100%, stage the candidate at 0%, require its unauthenticated /version
answer to equal the merge SHA, and only then promote the candidate to
100%. A failed candidate check must leave the old version serving and
must never promote the candidate.
"""

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HELPER = ROOT / ".github" / "scripts" / "cf-worker-version-release.sh"
GENERIC_WORKFLOW = ROOT / ".github" / "workflows" / "cf-worker-versions-release.yml"
GITHUB_CI_WORKFLOW = ROOT / ".github" / "workflows" / "github-ci-worker-deploy.yml"

OLD_VERSION = "11111111-1111-4111-8111-111111111111"
CANDIDATE_VERSION = "22222222-2222-4222-8222-222222222222"
OLD_COMMIT = "b" * 40
MERGE_COMMIT = "a" * 40
HEALTH_URL = "https://github-ci.developing-today.workers.dev/version"


@unittest.skipUnless(
    HELPER.is_file(), "release helper is added by the implementation slice"
)
class VersionReleaseFixtureTest(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp(prefix="cf-worker-version-release-"))
        self.addCleanup(
            lambda: __import__("shutil").rmtree(self.tmp, ignore_errors=True)
        )
        self.wrangler_log = self.tmp / "wrangler.jsonl"
        self.curl_log = self.tmp / "curl.jsonl"
        self.github_output = self.tmp / "github-output"
        self.events_log = self.tmp / "events.jsonl"
        self.wrangler = self.tmp / "wrangler"
        self.curl = self.tmp / "curl"
        self.wrangler.write_text(
            "#!/usr/bin/env python3\n"
            "import json, os, sys\n"
            "args = sys.argv[1:]\n"
            "record = {'tool': 'wrangler', 'args': args}\n"
            "with open(os.environ['WRANGLER_LOG'], 'a') as f: f.write(json.dumps(args) + '\\n')\n"
            "with open(os.environ['EVENT_LOG'], 'a') as f: f.write(json.dumps(record) + '\\n')\n"
            "if args[:2] == ['deployments', 'status']:\n"
            " print(json.dumps({'versions': [{'version_id': '"
            + OLD_VERSION
            + "', 'percentage': 100}]}))\n"
            "elif args[:2] == ['versions', 'upload']:\n"
            " print('Version ID: " + CANDIDATE_VERSION + "')\n"
            "elif args[:2] == ['versions', 'view']:\n"
            " mode = os.environ.get('CURL_MODE')\n"
            " if mode == 'view-failure':\n"
            "  print('sensitive-stderr [code: 10000]', file=sys.stderr); sys.exit(7)\n"
            " if mode == 'invalid-json':\n"
            "  print('sensitive-response-not-json'); sys.exit(0)\n"
            " bindings = ["
            "{'name':'GHB_EVENTS','type':'kv_namespace','namespace_id':'46b1fe46e6434c5fa509556ed3a53ea2'},"
            "{'name':'DRAIN_BEARER','type':'secret_text'},"
            "{'name':'GITHUB_WEBHOOK_SECRET','type':'secret_text'}]\n"
            " if mode == 'missing-secret': bindings.pop()\n"
            " if mode == 'wrong-kv': bindings[0]['namespace_id'] = 'wrong'\n"
            " print(json.dumps({'id': args[2], 'resources': {'bindings': bindings}}))\n"
            "elif args[:2] == ['versions', 'deploy']:\n"
            " print('deployed')\n"
            "else:\n"
            " print('unexpected wrangler command', args, file=sys.stderr); sys.exit(2)\n"
        )
        self.wrangler.chmod(0o755)
        self.curl.write_text(
            "#!/usr/bin/env python3\n"
            "import json, os, sys\n"
            "args = sys.argv[1:]\n"
            "header = next((x for x in args if x.startswith('Cloudflare-Workers-Version-Overrides:')), '')\n"
            "record = {'tool': 'curl', 'override': bool(header), 'args': args}\n"
            "with open(os.environ['CURL_LOG'], 'a') as f: f.write(json.dumps({'override': bool(header), 'args': args}) + '\\n')\n"
            "with open(os.environ['EVENT_LOG'], 'a') as f: f.write(json.dumps(record) + '\\n')\n"
            "if os.environ.get('CURL_MODE') == 'candidate-mismatch' and header:\n"
            " print(json.dumps({'ok': True, 'service': 'github-ci', 'version': os.environ['OLD_COMMIT']}))\n"
            "elif os.environ.get('CURL_MODE') == 'post-promote-mismatch' and not header:\n"
            " print(json.dumps({'ok': True, 'service': 'github-ci', 'version': os.environ['OLD_COMMIT']}))\n"
            "else:\n"
            " print(json.dumps({'ok': True, 'service': 'github-ci', 'version': os.environ['MERGE_COMMIT']}))\n"
        )
        self.curl.chmod(0o755)

    def run_helper(self, mode="success", extra_args=()):
        env = dict(os.environ)
        env.update(
            {
                "WRANGLER_LOG": str(self.wrangler_log),
                "CURL_LOG": str(self.curl_log),
                "EVENT_LOG": str(self.events_log),
                "OLD_COMMIT": OLD_COMMIT,
                "MERGE_COMMIT": MERGE_COMMIT,
                "CURL_MODE": mode,
            }
        )
        command = [
            "bash",
            str(HELPER),
            "--worker",
            "github-ci",
            "--commit",
            MERGE_COMMIT,
            "--health-url",
            HEALTH_URL,
            "--wrangler-bin",
            str(self.wrangler),
            "--curl-bin",
            str(self.curl),
            "--github-output",
            str(self.github_output),
            "--attempts",
            "2",
            "--delay-seconds",
            "0",
            *extra_args,
        ]
        return subprocess.run(command, env=env, text=True, capture_output=True)

    def wrangler_calls(self):
        return [json.loads(line) for line in self.wrangler_log.read_text().splitlines()]

    def events(self):
        return [json.loads(line) for line in self.events_log.read_text().splitlines()]

    def test_success_stages_zero_then_checks_exact_sha_then_promotes(self):
        result = self.run_helper()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        calls = self.wrangler_calls()
        stage = next(
            i
            for i, args in enumerate(calls)
            if args[:2] == ["versions", "deploy"]
            and OLD_VERSION + "@100" in args
            and CANDIDATE_VERSION + "@0" in args
        )
        promote = next(
            i
            for i, args in enumerate(calls)
            if args[:2] == ["versions", "deploy"] and CANDIDATE_VERSION + "@100" in args
        )
        checks = [json.loads(line) for line in self.curl_log.read_text().splitlines()]
        self.assertTrue(
            checks[0]["override"], "candidate health must use a version override"
        )
        self.assertLess(stage, promote)
        events = self.events()
        candidate_gate = next(
            i
            for i, item in enumerate(events)
            if item["tool"] == "curl" and item["override"]
        )
        promote_event = next(
            i
            for i, item in enumerate(events)
            if item["tool"] == "wrangler" and CANDIDATE_VERSION + "@100" in item["args"]
        )
        self.assertLess(
            candidate_gate,
            promote_event,
            "the exact-SHA gate must precede 100% promotion",
        )
        self.assertEqual(
            len(checks), 2, "candidate and post-promotion health are both checked"
        )
        outputs = self.github_output.read_text()
        self.assertIn("deployed_commit=" + MERGE_COMMIT, outputs)
        self.assertIn("version_id=" + CANDIDATE_VERSION, outputs)

    def test_preuploaded_candidate_uses_the_same_fail_closed_gate(self):
        result = self.run_helper(extra_args=("--version-id", CANDIDATE_VERSION))
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        calls = self.wrangler_calls()
        self.assertFalse(any(args[:2] == ["versions", "upload"] for args in calls))
        self.assertTrue(
            any(
                args[:2] == ["versions", "deploy"]
                and OLD_VERSION + "@100" in args
                and CANDIDATE_VERSION + "@0" in args
                for args in calls
            )
        )
        self.assertTrue(
            any(
                args[:2] == ["versions", "deploy"]
                and CANDIDATE_VERSION + "@100" in args
                for args in calls
            )
        )

    def test_malformed_preuploaded_candidate_is_rejected_before_external_commands(self):
        result = self.run_helper(extra_args=("--version-id", "not-a-version"))
        self.assertEqual(result.returncode, 2, result.stdout + result.stderr)
        self.assertFalse(
            self.wrangler_log.exists(), "invalid ids must not run wrangler"
        )
        self.assertFalse(
            self.curl_log.exists(), "invalid ids must not make network requests"
        )

    def test_candidate_mismatch_never_promotes_and_restores_previous(self):
        result = self.run_helper(mode="candidate-mismatch")
        self.assertNotEqual(result.returncode, 0, result.stdout)
        calls = self.wrangler_calls()
        self.assertTrue(
            any(
                args[:2] == ["versions", "deploy"] and CANDIDATE_VERSION + "@0" in args
                for args in calls
            )
        )
        self.assertTrue(
            any(
                args[:2] == ["versions", "deploy"] and args[2] == OLD_VERSION + "@100"
                for args in calls
            )
        )
        self.assertFalse(
            any(
                args[:2] == ["versions", "deploy"]
                and CANDIDATE_VERSION + "@100" in args
                for args in calls
            )
        )
        events = self.events()
        failed_gate = max(
            i
            for i, item in enumerate(events)
            if item["tool"] == "curl" and item["override"]
        )
        rollback = next(
            i
            for i, item in enumerate(events)
            if i > failed_gate
            and item["tool"] == "wrangler"
            and OLD_VERSION + "@100" in item["args"]
        )
        self.assertLess(
            failed_gate,
            rollback,
            "a failed candidate check restores the prior serving version",
        )

    def test_secrets_file_is_forwarded_only_to_candidate_upload(self):
        secret_file = self.tmp / "secrets.json"
        secret_file.write_text('{"DRAIN_BEARER":"test","GITHUB_WEBHOOK_SECRET":"test"}')
        result = self.run_helper(extra_args=("--secrets-file", str(secret_file)))
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        upload = next(
            args for args in self.wrangler_calls() if args[:2] == ["versions", "upload"]
        )
        self.assertIn("--secrets-file", upload)
        self.assertEqual(upload[upload.index("--secrets-file") + 1], str(secret_file))
        self.assertFalse(
            any(
                "--secrets-file" in args
                for args in self.wrangler_calls()
                if args[:2] != ["versions", "upload"]
            )
        )

    def test_version_checker_requires_secret_and_kv_bindings_before_staging(self):
        result = self.run_helper(
            extra_args=(
                "--version-checker",
                str(
                    ROOT / "infra" / "github-backup" / "worker" / "release-version.mjs"
                ),
            )
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        calls = self.wrangler_calls()
        viewed = next(
            i for i, args in enumerate(calls) if args[:2] == ["versions", "view"]
        )
        staged = next(
            i
            for i, args in enumerate(calls)
            if args[:2] == ["versions", "deploy"] and CANDIDATE_VERSION + "@0" in args
        )
        self.assertLess(
            viewed, staged, "the binding gate must pass before candidate staging"
        )

    def test_metadata_gate_failures_have_distinct_safe_diagnostics(self):
        # Oracle: view/JSON/checker failures are distinguishable but none may
        # stage, promote, poll health, publish outputs, or disclose raw data.
        checker = ROOT / "infra/github-backup/worker/release-version.mjs"
        cases = {
            "view-failure": "metadata lookup failed (wrangler exit 7; API codes 10000)",
            "invalid-json": "metadata is not valid JSON",
            "missing-secret": "binding checker rejected metadata (exit 1)",
            "wrong-kv": "binding checker rejected metadata (exit 1)",
        }
        for mode, diagnostic in cases.items():
            with self.subTest(mode=mode):
                self.wrangler_log.unlink(missing_ok=True)
                result = self.run_helper(
                    mode=mode,
                    extra_args=("--version-checker", str(checker)),
                )
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(diagnostic, result.stderr)
                self.assertIn(CANDIDATE_VERSION, result.stderr)
                self.assertIn("serving deployment is unchanged", result.stderr)
                self.assertNotIn("sensitive-", result.stdout + result.stderr)
                self.assertFalse(
                    any(
                        args[:2] == ["versions", "deploy"]
                        for args in self.wrangler_calls()
                    )
                )
                self.assertFalse(self.curl_log.exists())
                self.assertFalse(self.github_output.exists())

    def test_arbitrary_checker_output_is_not_logged(self):
        # Oracle: a checker failure cannot expose a response embedded in an
        # exception, even when it is not one of the bundled validators.
        checker = self.tmp / "reject.mjs"
        checker.write_text("console.error('sensitive-checker-error'); process.exit(9);")
        result = self.run_helper(extra_args=("--version-checker", str(checker)))
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("binding checker rejected metadata (exit 9)", result.stderr)
        self.assertNotIn("sensitive-", result.stdout + result.stderr)
        self.assertFalse(
            any(args[:2] == ["versions", "deploy"] for args in self.wrangler_calls())
        )
        self.assertFalse(self.curl_log.exists())
        self.assertFalse(self.github_output.exists())

    def test_post_promotion_mismatch_rolls_back(self):
        result = self.run_helper(mode="post-promote-mismatch")
        self.assertNotEqual(result.returncode, 0, result.stdout)
        calls = self.wrangler_calls()
        promote = next(
            i
            for i, args in enumerate(calls)
            if args[:2] == ["versions", "deploy"] and CANDIDATE_VERSION + "@100" in args
        )
        rollback = next(
            i
            for i, args in enumerate(calls)
            if i > promote
            and args[:2] == ["versions", "deploy"]
            and OLD_VERSION + "@100" in args
        )
        self.assertLess(promote, rollback)

    def test_unknown_argument_is_rejected_before_external_commands(self):
        result = self.run_helper(extra_args=("--bogus",))
        self.assertEqual(result.returncode, 2, result.stdout + result.stderr)
        self.assertFalse(
            self.wrangler_log.exists(), "usage errors must not run wrangler"
        )
        self.assertFalse(
            self.curl_log.exists(), "usage errors must not make a network request"
        )


@unittest.skipUnless(
    HELPER.is_file(), "release helper is added by the implementation slice"
)
class CfVersionReleaseFixtureTest(unittest.TestCase):
    """Same fail-closed oracle as the wrangler fixture, driven through
    the cf CLI shapes (#35124): deployments list (newest by created_on
    wins, envelope or bare list), versions create, versions get,
    deployments create with a --versions JSON traffic split."""

    ANCIENT_VERSION = "33333333-3333-4333-8333-333333333333"

    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp(prefix="cf-worker-version-release-cf-"))
        self.addCleanup(
            lambda: __import__("shutil").rmtree(self.tmp, ignore_errors=True)
        )
        self.cf_log = self.tmp / "cf.jsonl"
        self.curl_log = self.tmp / "curl.jsonl"
        self.github_output = self.tmp / "github-output"
        self.events_log = self.tmp / "events.jsonl"
        self.cf = self.tmp / "cf"
        self.curl = self.tmp / "curl"
        self.cf.write_text(
            "#!/usr/bin/env python3\n"
            "import json, os, sys\n"
            "args = sys.argv[1:]\n"
            "record = {'tool': 'cf', 'args': args}\n"
            "if args[:3] == ['workers', 'deployments', 'create']:\n"
            " record['versions'] = json.loads(args[args.index('--versions') + 1])\n"
            "with open(os.environ['CF_LOG'], 'a') as f: f.write(json.dumps(record) + '\\n')\n"
            "with open(os.environ['EVENT_LOG'], 'a') as f: f.write(json.dumps(record) + '\\n')\n"
            "if args[:3] == ['workers', 'deployments', 'list']:\n"
            " deployments = [\n"
            "  {'id': 'd-new', 'created_on': '2026-02-01T00:00:00Z', 'versions': [{'version_id': '"
            + OLD_VERSION
            + "', 'percentage': 100}]},\n"
            "  {'id': 'd-old', 'created_on': '2026-01-01T00:00:00Z', 'versions': [{'version_id': '"
            + self.ANCIENT_VERSION
            + "', 'percentage': 100}]},\n"
            " ]\n"
            " shape = os.environ.get('CF_LIST_SHAPE', 'deployments')\n"
            " payload = deployments if shape == 'bare' else ({'success': True, 'result': deployments} if shape == 'envelope' else {'deployments': deployments})\n"
            " print(json.dumps(payload))\n"
            "elif args[:3] == ['workers', 'versions', 'create']:\n"
            " if os.environ.get('CF_CREATE_SHAPE') != 'no-id':\n"
            "  print('Worker Version ID: " + CANDIDATE_VERSION + "', file=sys.stderr)\n"
            "elif args[:3] == ['workers', 'versions', 'get']:\n"
            " mode = os.environ.get('CURL_MODE')\n"
            " if mode == 'view-failure':\n"
            "  print('sensitive-stderr [code: 10000]', file=sys.stderr); sys.exit(7)\n"
            " if mode == 'invalid-json':\n"
            "  print('sensitive-response-not-json'); sys.exit(0)\n"
            " bindings = ["
            "{'name':'GHB_EVENTS','type':'kv_namespace','namespace_id':'46b1fe46e6434c5fa509556ed3a53ea2'},"
            "{'name':'DRAIN_BEARER','type':'secret_text'},"
            "{'name':'GITHUB_WEBHOOK_SECRET','type':'secret_text'}]\n"
            " if mode == 'missing-secret': bindings.pop()\n"
            " if mode == 'wrong-kv': bindings[0]['namespace_id'] = 'wrong'\n"
            " vid = args[3] if args[3] != 'latest' else '" + CANDIDATE_VERSION + "'\n"
            " print(json.dumps({'id': vid, 'resources': {'bindings': bindings}}))\n"
            "elif args[:3] == ['workers', 'deployments', 'create']:\n"
            " print(json.dumps({'id': 'd-candidate'}))\n"
            "else:\n"
            " print('unexpected cf command', args, file=sys.stderr); sys.exit(2)\n"
        )
        self.cf.chmod(0o755)
        self.curl.write_text(
            "#!/usr/bin/env python3\n"
            "import json, os, sys\n"
            "args = sys.argv[1:]\n"
            "header = next((x for x in args if x.startswith('Cloudflare-Workers-Version-Overrides:')), '')\n"
            "record = {'tool': 'curl', 'override': bool(header), 'args': args}\n"
            "with open(os.environ['CURL_LOG'], 'a') as f: f.write(json.dumps({'override': bool(header), 'args': args}) + '\\n')\n"
            "with open(os.environ['EVENT_LOG'], 'a') as f: f.write(json.dumps(record) + '\\n')\n"
            "if os.environ.get('CURL_MODE') == 'candidate-mismatch' and header:\n"
            " print(json.dumps({'ok': True, 'service': 'github-ci', 'version': os.environ['OLD_COMMIT']}))\n"
            "elif os.environ.get('CURL_MODE') == 'post-promote-mismatch' and not header:\n"
            " print(json.dumps({'ok': True, 'service': 'github-ci', 'version': os.environ['OLD_COMMIT']}))\n"
            "else:\n"
            " print(json.dumps({'ok': True, 'service': 'github-ci', 'version': os.environ['MERGE_COMMIT']}))\n"
        )
        self.curl.chmod(0o755)

    def run_helper(self, mode="success", extra_args=(), extra_env=None):
        env = dict(os.environ)
        env.update(
            {
                "CF_LOG": str(self.cf_log),
                "CURL_LOG": str(self.curl_log),
                "EVENT_LOG": str(self.events_log),
                "OLD_COMMIT": OLD_COMMIT,
                "MERGE_COMMIT": MERGE_COMMIT,
                "CURL_MODE": mode,
            }
        )
        env.pop("GITHUB_SHA", None)
        if extra_env:
            env.update(extra_env)
        command = [
            "bash",
            str(HELPER),
            "--worker",
            "github-ci",
            "--commit",
            MERGE_COMMIT,
            "--health-url",
            HEALTH_URL,
            "--cf-bin",
            str(self.cf),
            "--curl-bin",
            str(self.curl),
            "--github-output",
            str(self.github_output),
            "--attempts",
            "2",
            "--delay-seconds",
            "0",
            *extra_args,
        ]
        return subprocess.run(command, env=env, text=True, capture_output=True)

    def cf_calls(self):
        return [json.loads(line) for line in self.cf_log.read_text().splitlines()]

    def deployment_creates(self):
        return [
            call["versions"]
            for call in self.cf_calls()
            if call["args"][:3] == ["workers", "deployments", "create"]
        ]

    def test_success_stages_zero_then_checks_exact_sha_then_promotes(self):
        result = self.run_helper()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        creates = self.deployment_creates()
        stage = [
            {"version_id": OLD_VERSION, "percentage": 100},
            {"version_id": CANDIDATE_VERSION, "percentage": 0},
        ]
        promote = [{"version_id": CANDIDATE_VERSION, "percentage": 100}]
        self.assertIn(stage, creates)
        self.assertIn(promote, creates)
        self.assertLess(creates.index(stage), creates.index(promote))
        # The serving version came from the NEWEST deployment, not the
        # first listed and not the older deployment's version.
        self.assertNotIn(
            [{"version_id": self.ANCIENT_VERSION, "percentage": 100}], creates[:1]
        )
        upload = next(
            call["args"]
            for call in self.cf_calls()
            if call["args"][:3] == ["workers", "versions", "create"]
        )
        self.assertNotIn("--var", upload)
        self.assertIn("--worker", upload)
        checks = [json.loads(line) for line in self.curl_log.read_text().splitlines()]
        self.assertTrue(checks[0]["override"])
        self.assertEqual(len(checks), 2)
        outputs = self.github_output.read_text()
        self.assertIn("deployed_commit=" + MERGE_COMMIT, outputs)
        self.assertIn("version_id=" + CANDIDATE_VERSION, outputs)

    def test_alternate_list_shapes_are_accepted(self):
        # The default fixture shape is the real cf one
        # ({"deployments": [...]}); the parser also accepts a bare list
        # and a result envelope.
        for shape in ("bare", "envelope"):
            with self.subTest(shape=shape):
                self.cf_log.unlink(missing_ok=True)
                self.curl_log.unlink(missing_ok=True)
                self.events_log.unlink(missing_ok=True)
                self.github_output.unlink(missing_ok=True)
                result = self.run_helper(extra_env={"CF_LIST_SHAPE": shape})
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                self.assertIn(
                    [{"version_id": CANDIDATE_VERSION, "percentage": 100}],
                    self.deployment_creates(),
                )

    def test_candidate_mismatch_never_promotes_and_restores_previous(self):
        result = self.run_helper(mode="candidate-mismatch")
        self.assertNotEqual(result.returncode, 0, result.stdout)
        creates = self.deployment_creates()
        self.assertIn([{"version_id": OLD_VERSION, "percentage": 100}], creates)
        self.assertNotIn(
            [{"version_id": CANDIDATE_VERSION, "percentage": 100}], creates
        )

    def test_upload_without_printed_id_falls_back_to_latest_version(self):
        # cf's upload report is human output on stderr; if a cf build
        # ever stops printing the version id, the driver resolves the
        # candidate through `versions get latest` instead of failing.
        result = self.run_helper(extra_env={"CF_CREATE_SHAPE": "no-id"})
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        calls = self.cf_calls()
        self.assertTrue(
            any(
                call["args"][:4] == ["workers", "versions", "get", "latest"]
                for call in calls
            )
        )
        self.assertIn(
            [{"version_id": CANDIDATE_VERSION, "percentage": 100}],
            self.deployment_creates(),
        )

    def test_post_promotion_mismatch_rolls_back(self):
        result = self.run_helper(mode="post-promote-mismatch")
        self.assertNotEqual(result.returncode, 0, result.stdout)
        creates = self.deployment_creates()
        promote = creates.index([{"version_id": CANDIDATE_VERSION, "percentage": 100}])
        rollback = next(
            i
            for i, versions in enumerate(creates)
            if i > promote
            and versions == [{"version_id": OLD_VERSION, "percentage": 100}]
        )
        self.assertLess(promote, rollback)

    def test_secrets_file_is_forwarded_only_to_version_create(self):
        secret_file = self.tmp / "secrets.json"
        secret_file.write_text('{"DRAIN_BEARER":"test","GITHUB_WEBHOOK_SECRET":"test"}')
        result = self.run_helper(extra_args=("--secrets-file", str(secret_file)))
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        upload = next(
            call["args"]
            for call in self.cf_calls()
            if call["args"][:3] == ["workers", "versions", "create"]
        )
        self.assertIn("--secrets-file", upload)
        self.assertEqual(upload[upload.index("--secrets-file") + 1], str(secret_file))
        self.assertFalse(
            any(
                "--secrets-file" in call["args"]
                for call in self.cf_calls()
                if call["args"][:3] != ["workers", "versions", "create"]
            )
        )

    def test_version_checker_gate_and_cf_diagnostics(self):
        checker = (
            ROOT / "infra" / "github-backup" / "worker" / "release-version.mjs"
        )
        result = self.run_helper(extra_args=("--version-checker", str(checker)))
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        calls = self.cf_calls()
        viewed = next(
            i
            for i, call in enumerate(calls)
            if call["args"][:3] == ["workers", "versions", "get"]
        )
        staged = next(
            i
            for i, call in enumerate(calls)
            if call["args"][:3] == ["workers", "deployments", "create"]
        )
        self.assertLess(viewed, staged)
        self.cf_log.unlink()
        result = self.run_helper(
            mode="view-failure", extra_args=("--version-checker", str(checker))
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(
            "metadata lookup failed (cf exit 7; API codes 10000)", result.stderr
        )
        self.assertNotIn("sensitive-", result.stdout + result.stderr)
        self.assertFalse(
            any(
                call["args"][:3] == ["workers", "deployments", "create"]
                for call in self.cf_calls()
            )
        )

    def test_github_sha_mismatch_is_refused_before_any_cf_call(self):
        result = self.run_helper(extra_env={"GITHUB_SHA": OLD_COMMIT})
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("GITHUB_SHA is set to a different commit", result.stderr)
        self.assertFalse(self.cf_log.exists(), "mismatch must not run cf")
        self.assertFalse(self.curl_log.exists())

    def test_both_bins_and_neither_bin_are_usage_errors(self):
        env = dict(os.environ)
        env.update(
            {
                "CF_LOG": str(self.cf_log),
                "CURL_LOG": str(self.curl_log),
                "EVENT_LOG": str(self.events_log),
            }
        )
        base = [
            "bash",
            str(HELPER),
            "--worker",
            "github-ci",
            "--commit",
            MERGE_COMMIT,
            "--health-url",
            HEALTH_URL,
            "--curl-bin",
            str(self.curl),
            "--github-output",
            str(self.github_output),
        ]
        both = subprocess.run(
            base + ["--cf-bin", str(self.cf), "--wrangler-bin", str(self.cf)],
            env=env,
            text=True,
            capture_output=True,
        )
        self.assertEqual(both.returncode, 2, both.stdout + both.stderr)
        neither = subprocess.run(base, env=env, text=True, capture_output=True)
        self.assertEqual(neither.returncode, 2, neither.stdout + neither.stderr)
        self.assertFalse(self.cf_log.exists())


class ReleaseWorkflowWiringTest(unittest.TestCase):
    def test_auto_deploy_and_manual_versions_flow_share_the_fail_closed_helper(self):
        github_ci = GITHUB_CI_WORKFLOW.read_text()
        generic = GENERIC_WORKFLOW.read_text()
        self.assertIn(".github/scripts/cf-worker-version-release.sh", github_ci)
        self.assertIn(".github/scripts/cf-worker-version-release.sh", generic)
        self.assertNotIn("npx wrangler deploy --var", github_ci)

    def test_github_ci_release_uses_its_worker_config_directory(self):
        github_ci = GITHUB_CI_WORKFLOW.read_text()
        release_step = github_ci.split(
            "- name: Stage, verify, then promote the exact commit", 1
        )[1].split("\n  record:", 1)[0]
        self.assertIn("working-directory: pkgs/github-ci/worker", release_step)
        self.assertIn(
            'bash "$GITHUB_WORKSPACE/.github/scripts/cf-worker-version-release.sh"',
            release_step,
        )
        self.assertIn('--wrangler-bin "$PWD/node_modules/.bin/wrangler"', release_step)

    def test_pm_dispatch_keeps_its_owned_release_path(self):
        generic = GENERIC_WORKFLOW.read_text()
        self.assertIn(
            'if [ "$OPERATION" = "deploy" ] && [ "$WORKER" = "pm-dispatch-hosted" ] && [ -n "$previous" ]; then',
            generic,
        )
        self.assertIn(
            'if [ "$OPERATION" = "deploy" ] && [ "$WORKER" = "pm-dispatch-hosted" ] && [ -z "$previous" ]; then',
            generic,
        )

    def test_github_ci_push_path_calls_exact_version_release(self):
        github_ci = GITHUB_CI_WORKFLOW.read_text()
        generic = GENERIC_WORKFLOW.read_text()
        self.assertRegex(github_ci, r'paths:[\s\S]*?"pkgs/github-ci/worker/\*\*"')
        self.assertIn('--commit "$GITHUB_SHA"', github_ci)
        self.assertIn('--health-url "$VERSION_URL"', generic)
        self.assertIn(' [ "$WORKER" != "pm-dispatch-hosted" ] ', generic)
        self.assertIn("VERSION:${GITHUB_SHA}", generic)


if __name__ == "__main__":
    unittest.main(verbosity=2)
