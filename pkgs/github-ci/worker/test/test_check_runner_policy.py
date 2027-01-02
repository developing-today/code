"""Static policy test enforcing the authoritative P0-7 check orchestrator runner policy.

Oracle: P0-7 / #37008 (2027-01-02, superseding #34917, #34932, and #37192 per owner
directive Requests #15 & #41):
- fleet-check-orchestrator.yml runs its `resolve` job statically on `ubuntu-24.04`
  and outputs `provider` and `runs_on`.
- `execute` depends on `resolve` (`needs: resolve`) and uses
  `runs-on: ${{ needs.resolve.outputs.runs_on }}`.
- `blacksmith` is an allowed `runner` choice in `workflow_dispatch`.
- `checks_orchestrator.ts` `selectRunner` does not hardcode unconditional
  `return "github"` and routes `developing-today/*` and `developing-today-forks/*`
  to `"blacksmith"` under `"auto"`.
- Reusable workflows (`deploy-flake-checks.yml`, `id-docs.yml`) keep static
  GitHub-hosted `runs-on` labels.
"""

from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[4]


def _extract_job_block(active_yaml: str, job_name: str) -> str:
    match = re.search(
        rf"^  {re.escape(job_name)}:\n((?:^(?:    .*|\s*)\n)*)",
        active_yaml + "\n",
        re.M,
    )
    if not match:
        raise AssertionError(
            f"Job '{job_name}' not found in fleet-check-orchestrator.yml"
        )
    return match.group(1)


class CheckRunnerPolicy(unittest.TestCase):
    def test_orchestrator_enforces_p07_blacksmith_first_with_ubuntu_resolve(self):
        text = (ROOT / ".github/workflows/fleet-check-orchestrator.yml").read_text()
        active = "\n".join(
            line for line in text.splitlines() if not line.lstrip().startswith("#")
        )

        # workflow_dispatch must allow blacksmith alongside auto and github
        self.assertRegex(active, r"(?m)^\s*-\s*blacksmith\s*$")
        self.assertRegex(active, r"(?m)^\s*-\s*auto\s*$")
        self.assertRegex(active, r"(?m)^\s*-\s*github\s*$")

        # resolve job must run statically on ubuntu-24.04 and emit provider + runs_on
        resolve_block = _extract_job_block(active, "resolve")
        self.assertEqual(
            re.findall(r"^\s+runs-on:\s*(.*?)\s*$", resolve_block, re.M),
            ["ubuntu-24.04"],
        )
        self.assertRegex(
            resolve_block,
            r"(?m)^\s+provider:\s*\$\{\{\s*steps\.select\.outputs\.provider\s*\}\}\s*$",
        )
        self.assertRegex(
            resolve_block,
            r"(?m)^\s+runs_on:\s*\$\{\{\s*steps\.select\.outputs\.runs_on\s*\}\}\s*$",
        )
        self.assertIn("blacksmith-4vcpu-ubuntu-2404", resolve_block)

        # execute job must depend on resolve and consume needs.resolve.outputs.runs_on
        execute_block = _extract_job_block(active, "execute")
        self.assertRegex(execute_block, r"(?m)^\s+needs:\s*resolve\s*$")
        self.assertEqual(
            re.findall(r"^\s+runs-on:\s*(.*?)\s*$", execute_block, re.M),
            ["${{ needs.resolve.outputs.runs_on }}"],
        )
        self.assertEqual(
            re.findall(r"^\s*RUNNER_PROVIDER:[ \t]*(.+)$", execute_block, re.M),
            [
                "${{ needs.resolve.outputs.provider }}",
                "${{ needs.resolve.outputs.provider }}",
            ],
        )
        self.assertEqual(
            re.findall(r"^\s*RUNNER_LABEL:[ \t]*(.+)$", execute_block, re.M),
            [
                "${{ needs.resolve.outputs.runs_on }}",
                "${{ needs.resolve.outputs.runs_on }}",
            ],
        )

        # Reusable workflows stay wired and statically GitHub-hosted
        self.assertIn("uses: ./.github/workflows/deploy-flake-checks.yml", active)
        self.assertIn("uses: ./.github/workflows/id-docs.yml", active)
        for reusable in ("deploy-flake-checks.yml", "id-docs.yml"):
            body = (ROOT / ".github/workflows" / reusable).read_text()
            for label in re.findall(r"^\s+runs-on:\s*(.*?)\s*$", body, re.M):
                self.assertNotIn("blacksmith", label.lower())
                self.assertNotIn("${{", label)

    def test_worker_select_runner_routes_orgs_to_blacksmith(self):
        ts = (ROOT / "pkgs/github-ci/worker/src/checks_orchestrator.ts").read_text()
        fn_match = re.search(
            r"export function selectRunner\(([^)]*)\):\s*RunnerProvider\s*\{(.*?)\n\}",
            ts,
            re.S,
        )
        self.assertIsNotNone(
            fn_match, "selectRunner() not found in checks_orchestrator.ts"
        )
        params, body = fn_match.group(1), fn_match.group(2)
        self.assertNotIn(
            "_repo", params, "selectRunner must inspect repo rather than ignoring it"
        )
        self.assertIn('repo.startsWith("developing-today/")', body)
        self.assertIn('repo.startsWith("developing-today-forks/")', body)
        self.assertIn('return "blacksmith";', body)
        self.assertIn(
            'if (norm === "blacksmith" || norm === "github") return norm;', body
        )


if __name__ == "__main__":
    unittest.main()
