"""Functional regression tests for the org-run hexadecimal-ref guard."""

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
VALIDATOR = ROOT / "scripts/org-run/validate-hex-refs.sh"


class OrgRunHexRefTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="org-run-hex-refs-")
        self.addCleanup(self.temp.cleanup)
        self.bin = Path(self.temp.name) / "bin"
        self.bin.mkdir()
        fake_git = self.bin / "git"
        fake_git.write_text(
            "#!/usr/bin/env bash\n"
            "set -euo pipefail\n"
            "[ \"$1\" = ls-remote ] || exit 90\n"
            "shift 3\n"
            "for ref in \"$@\"; do\n"
            "  if jq -e --arg ref \"$ref\" 'index($ref) != null' <<<\"${FAKE_REFS:-[]}\" >/dev/null; then\n"
            "    printf '0123456789012345678901234567890123456789\\t%s\\n' \"$ref\"\n"
            "  fi\n"
            "done\n"
        )
        fake_git.chmod(0o755)

    def run_validator(self, matrix, refs=()):
        env = os.environ.copy()
        env.update(
            PATH=f"{self.bin}:{env['PATH']}",
            MATRIX_JSON=json.dumps(matrix),
            CLONE_TOKEN="test-token",
            FAKE_REFS=json.dumps(refs),
        )
        return subprocess.run(
            [str(VALIDATOR)],
            env=env,
            text=True,
            capture_output=True,
            check=False,
        )

    def test_existing_hex_branch_and_tag_are_accepted_in_single_mode(self):
        # Oracle: the remote-ref fixture contains these exact heads/tags; the guard must pass.
        result = self.run_validator(
            [
                {"mode": "single", "repo": "developing-today/code", "ref": "deadbeef"},
                {"mode": "single", "repo": "developing-today-forks/opencode", "ref": "cafebabe"},
            ],
            ["refs/heads/deadbeef", "refs/tags/cafebabe"],
        )
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_single_mode_rejects_unresolved_abbreviated_commit(self):
        # Oracle: no matching head or tag exists, so an abbreviated SHA must fail before checkout.
        result = self.run_validator(
            [{"mode": "single", "repo": "developing-today/code", "ref": "deadbeef"}]
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("ref looks like an abbreviated commit SHA", result.stdout)
        self.assertIn("developing-today/code@deadbeef", result.stdout)

    def test_together_mode_resolves_each_hex_ref_and_rejects_unresolved_abbreviation(self):
        # Oracle: the fixture includes one checkout ref but not the second; only the latter fails.
        result = self.run_validator(
            [
                {
                    "mode": "together",
                    "checkouts": [
                        {"repo": "developing-today/code", "ref": "deadbeef"},
                        {"repo": "developing-today-forks/openchamber", "ref": "badc0de"},
                    ],
                }
            ],
            ["refs/heads/deadbeef"],
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("ref looks like an abbreviated commit SHA", result.stdout)
        self.assertIn("developing-today-forks/openchamber@badc0de", result.stdout)
        self.assertIn("full 40-character SHA", result.stdout)

    def test_full_sha_remains_accepted_without_remote_ref_lookup(self):
        # Oracle: the full SHA bypasses the abbreviation guard, even with no matching branch/tag.
        full_sha = "0123456789abcdef0123456789abcdef01234567"
        result = self.run_validator(
            [{"mode": "single", "repo": "developing-today/code", "ref": full_sha}]
        )
        self.assertEqual(result.returncode, 0, result.stderr)


if __name__ == "__main__":
    unittest.main()
