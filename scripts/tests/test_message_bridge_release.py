#!/usr/bin/env python3
"""Fail-closed message-bridge release wiring contract.

Oracle: U6 / #18339 requires main pushes to build and test first, keep the
previous Worker at 100% while the candidate runs at 0%, verify the candidate
reports the exact merge SHA and live token fingerprint, and record the
deployed commit only after the normal route is checked.
"""

import os
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
WORKFLOW = ROOT / ".github" / "workflows" / "message-bridge-deploy.yml"
DEPLOY = ROOT / "pkgs" / "message-bridge" / "worker" / "deploy.mjs"


class MessageBridgeReleaseContractTest(unittest.TestCase):
    def test_live_routes_must_converge_before_recording(self):
        step = WORKFLOW.read_text().split("id: release", 1)[1].split("run: |", 1)[1]
        script = textwrap.dedent(step.split("\n  record:", 1)[0])
        sha = "a" * 40
        stale = "b" * 40
        for public, alias, rollback, expected in [
            (sha, "lag", "", sha),
            (sha, stale, "", None),
            (stale, sha, "", None),
            (stale, stale, "", None),
            (stale, stale, "rollback-id", stale),
            ("bad", "bad", "rollback-id", None),
            (sha, stale, "rollback-id", None),
        ]:
            with (
                self.subTest(public=public, alias=alias, rollback=rollback),
                tempfile.TemporaryDirectory() as tmp,
            ):
                output = Path(tmp) / "output"
                output.touch()
                mock = r"""
sleep() { touch "$GITHUB_OUTPUT.retry"; }
curl() {
    case "${!#}" in
        https://bridge.security.cab/version) value=$PUBLIC ;;
        https://message-bridge.developing-today.workers.dev/version)
            value=$ALIAS
            if [[ $value == lag ]]; then
                value=$STALE
                if [[ -e $GITHUB_OUTPUT.retry ]]; then value=$GITHUB_SHA; fi
            fi ;;
        *) return 1 ;;
    esac
    printf '{"ok":true,"service":"message-bridge","version":"%s"}' "$value"
}
"""
                result = subprocess.run(
                    ["bash", "-c", mock + script],
                    capture_output=True,
                    text=True,
                    env=dict(
                        os.environ,
                        GITHUB_SHA=sha,
                        PUBLIC=public,
                        ALIAS=alias,
                        STALE=stale,
                        ROLLBACK_VERSION=rollback,
                        GITHUB_OUTPUT=str(output),
                        GITHUB_STEP_SUMMARY=str(Path(tmp) / "summary"),
                    ),
                )
                self.assertEqual(result.returncode == 0, bool(expected), result.stderr)
                self.assertEqual(
                    output.read_text(),
                    f"deployed_commit={expected}\n" if expected else "",
                )

    def test_candidate_stays_at_zero_until_commit_and_token_gate_passes(self):
        source = DEPLOY.read_text()
        self.assertIn("stagedDeploymentVersions(previousId, version.id)", source)
        self.assertIn("Cloudflare-Workers-Version-Overrides", source)
        self.assertIn(
            "verifyStagedCandidate({ commit, versionId, fingerprint, version, health })",
            source,
        )
        self.assertIn("expectedCommit: sha", source)
        self.assertIn("candidate was not promoted", source)

    def test_workflow_builds_then_deploys_verifies_and_records(self):
        workflow = WORKFLOW.read_text()
        contract = workflow.index(
            "python3 scripts/tests/test_message_bridge_release.py"
        )
        build = workflow.index(
            "nix build --impure .#messageBridge .#messageBridgeDeploy"
        )
        deploy = workflow.index("      - name: Deploy\n")
        verify = workflow.index("      - name: Verify and expose deployed commit")
        record = workflow.index("run: bash .github/scripts/record-worker-deploy.sh")
        self.assertLess(contract, build)
        self.assertLess(build, deploy)
        self.assertLess(deploy, verify)
        self.assertLess(verify, record)
        self.assertIn(
            "deployed_commit: ${{ steps.release.outputs.deployed_commit }}", workflow
        )
        self.assertIn("deployed_commit=$deployed", workflow)
        self.assertIn("WORKER: message-bridge", workflow)
        self.assertIn("WORKFLOW: message-bridge-deploy.yml", workflow)


if __name__ == "__main__":
    unittest.main(verbosity=2)
