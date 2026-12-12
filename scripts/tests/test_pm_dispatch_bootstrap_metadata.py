"""Contract tests for the PM dispatch Worker first-deploy path.

Oracle: every successful bootstrap is followed by the shared release helper,
whose upload uses a source-derived tag and full-SHA message, and whose health
gate only promotes that tagged version after /version reports the same commit.
"""

import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WORKFLOW = (ROOT / ".github/workflows/cf-worker-versions-release.yml").read_text()


class PmDispatchBootstrapMetadataTest(unittest.TestCase):
    def test_bootstrap_follows_initial_health_with_tagged_release_gate(self):
        condition = 'if [ "$OPERATION" = "deploy" ] && [ "$WORKER" = "pm-dispatch-hosted" ] && [ -z "$previous" ]; then'
        start = WORKFLOW.index(condition)
        end = WORKFLOW.index(
            'if [ "$OPERATION" = "deploy" ]; then', start + len(condition)
        )
        bootstrap = WORKFLOW[start:end]

        bootstrap_health = bootstrap.index(
            "did not answer its PM bootstrap health gate"
        )
        helper = bootstrap.index(".github/scripts/cf-worker-version-release.sh")
        self.assertLess(bootstrap_health, helper)
        self.assertIn('"$WRANGLER_BIN" deploy --var "VERSION:${GITHUB_SHA}"', bootstrap)
        self.assertIn('--worker "$WORKER"', bootstrap)
        self.assertIn('--commit "$GITHUB_SHA"', bootstrap)
        self.assertIn('--health-url "$VERSION_URL"', bootstrap)
        self.assertIn('--wrangler-bin "$WRANGLER_BIN"', bootstrap)
        self.assertIn('--github-output "$GITHUB_OUTPUT"', bootstrap)
        self.assertIn("exit 0", bootstrap[helper:])

    def test_release_gate_uploads_source_tag_and_full_sha_message(self):
        helper = (ROOT / ".github/scripts/cf-worker-version-release.sh").read_text()
        self.assertIn('--tag "gha-${commit:0:12}"', helper)
        self.assertIn('--message "GHA deploy $commit"', helper)
        self.assertIn('observed="$(reported_version || true)"', helper)
        self.assertIn('[[ $observed == "$commit" ]]', helper)


if __name__ == "__main__":
    unittest.main()
