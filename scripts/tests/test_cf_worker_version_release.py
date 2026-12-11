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
            " print(json.dumps({'id': args[2], 'bindings': ["
            "{'name':'GHB_EVENTS','type':'kv_namespace','namespace_id':'46b1fe46e6434c5fa509556ed3a53ea2'},"
            "{'name':'DRAIN_BEARER','type':'secret_text'},"
            "{'name':'GITHUB_WEBHOOK_SECRET','type':'secret_text'}]}))\n"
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
