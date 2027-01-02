"""Check the workflow cannot allocate a disabled runner, even with legacy inputs."""

from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[4]


class CheckRunnerPolicy(unittest.TestCase):
    def test_orchestrator_has_only_static_github_runner(self):
        text = (ROOT / ".github/workflows/fleet-check-orchestrator.yml").read_text()
        active = "\n".join(
            line for line in text.splitlines() if not line.lstrip().startswith("#")
        )
        self.assertEqual(
            re.findall(r"^\s+runs-on:\s*(.*?)\s*$", active, re.M), ["ubuntu-24.04"]
        )
        self.assertNotRegex(active, r"(?im)^\s*-\s*blacksmith\s*$")
        self.assertEqual(
            re.findall(r"^\s*RUNNER_PROVIDER:[ \t]*(.+)$", active, re.M),
            ["github", "github"],
        )
        self.assertIn("RUNNER_PROVIDER: github", active)
        self.assertIn("RUNNER_LABEL: ubuntu-24.04", active)
        self.assertIn("uses: ./.github/workflows/deploy-flake-checks.yml", active)
        self.assertIn("uses: ./.github/workflows/id-docs.yml", active)
        for reusable in ("deploy-flake-checks.yml", "id-docs.yml"):
            body = (ROOT / ".github/workflows" / reusable).read_text()
            for label in re.findall(r"^\s+runs-on:\s*(.*?)\s*$", body, re.M):
                self.assertNotIn("blacksmith", label.lower())
                self.assertNotIn("${{", label)


if __name__ == "__main__":
    unittest.main()
