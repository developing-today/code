"""Regression tests for the feature-plan checker CLI."""

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / ".agents/skills/feature-plan/scripts/plan_check.py"


def step(number, name, path, requires="none", parallel=False):
    marker = "[P] " if parallel else ""
    indent = " " * (len(str(number)) + 2)
    return (
        f"{number}. **{marker}{name}**\n"
        f"{indent}- Tier: crucial. Goal: Check {name}. Enables: validation. "
        f"Requires: {requires}. Files: `{path}` Cites: #585.\n"
        f"{indent}- Test first: `python3 -m unittest`.\n"
        f"{indent}- Done when: `python3 -m unittest`.\n"
        f"{indent}- Size: S.\n"
    )


class PlanCheckTests(unittest.TestCase):
    def run_checker(self, plan, package=None):
        with tempfile.TemporaryDirectory(prefix="plan-check-test-") as temp:
            path = Path(temp) / "plan.md"
            path.write_text(plan, encoding="utf-8")
            command = [sys.executable, "-I", str(SCRIPT), str(path)]
            if package is not None:
                command.append(str(package))
            return subprocess.run(
                command,
                cwd=ROOT,
                text=True,
                capture_output=True,
                check=False,
            )

    def test_same_wave_duplicate_reports_duplicate_and_file_collision(self):
        plan = (
            "### Wave 1\n"
            + step(1, "first", "shared.md", parallel=True)
            + step(1, "second", "shared.md", parallel=True)
        )

        result = self.run_checker(plan)

        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("duplicate step number 1", result.stdout)
        self.assertIn("wave 1: shared.md written by steps 1, 1", result.stdout)

    def test_cross_wave_duplicate_is_rejected_and_names_both_waves(self):
        plan = (
            "### Wave 1\n"
            + step(1, "first", "first.md")
            + "### Wave 2\n"
            + step(1, "second", "second.md")
        )

        result = self.run_checker(plan)

        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("duplicate step number 1", result.stdout)
        self.assertIn("first in wave 1", result.stdout)
        self.assertIn("repeated in wave 2", result.stdout)

    def test_requires_prose_numbers_are_not_step_references(self):
        cases = [
            "1 and the Node 20 runtime",
            "1, per RFC 8446",
            "1 and Python 3.12",
            "1 (the lock layout)",
        ]
        for requires in cases:
            with self.subTest(requires=requires):
                plan = (
                    "### Wave 1\n"
                    + step(1, "first", "first.md")
                    + "### Wave 2\n"
                    + step(2, "second", "second.md", requires=requires)
                )

                result = self.run_checker(plan)

                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                self.assertIn("ok: 2 steps in 2 waves", result.stdout)

    def test_requires_number_list_still_parses_all_targets(self):
        plan = (
            "### Wave 1\n"
            + step(1, "first", "first.md")
            + "### Wave 2\n"
            + step(2, "second", "second.md", requires="1")
            + "### Wave 3\n"
            + step(3, "third", "third.md", requires="1, 2")
        )

        result = self.run_checker(plan)

        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("ok: 3 steps in 3 waves", result.stdout)

    def test_requires_bad_target_in_prose_sentence_still_fails(self):
        plan = (
            "### Wave 1\n"
            + step(1, "first", "first.md")
            + "### Wave 2\n"
            + step(2, "second", "second.md", requires="99 and the Node 20 runtime")
        )

        result = self.run_checker(plan)

        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("step 2: requires 99, not a lower step", result.stdout)
        self.assertNotIn("requires 20", result.stdout)

    def test_multidigit_steps_parse_and_require_every_field(self):
        indent = " " * (len("100") + 2)
        plan = (
            "### Wave 1\n"
            "10. **[P] step ten**\n"
            "    - Tier: crucial. Goal: Check. Enables: validation. Requires: none. "
            "Files: `ten.py`. Cites: #585.\n"
            "    - Test first: `python3 -m unittest`.\n"
            "    - Done when: `python3 -m unittest`.\n"
            "100. **[P] step one hundred**\n"
            f"{indent}- Tier: crucial. Goal: Check. Enables: validation. Requires: none. "
            "Files: `hundred.py`. Cites: #585.\n"
            f"{indent}- Test first: `python3 -m unittest`.\n"
            f"{indent}- Done when: `python3 -m unittest`.\n"
        )

        result = self.run_checker(plan)

        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("step 10: missing Size:", result.stdout)
        self.assertIn("step 100: missing Size:", result.stdout)

    def test_multidigit_steps_with_all_fields_pass(self):
        plan = "### Wave 1\n" + step(10, "step ten", "ten.py", parallel=True)
        plan += "### Wave 2\n" + step(100, "step one hundred", "hundred.py")

        result = self.run_checker(plan)

        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("ok: 2 steps in 2 waves", result.stdout)

    def test_decision_must_appear_in_cites_field(self):
        with tempfile.TemporaryDirectory(prefix="plan-check-package-") as temp:
            package = Path(temp)
            (package / "decisions").mkdir()
            (package / "decisions/D001-test.md").write_text(
                "# D001: Test decision\n\n- Source: stated (T001)\n",
                encoding="utf-8",
            )
            plan = (
                "### Wave 1\n"
                + step(1, "mentions D001 in Goal", "test.py")
            )

            result = self.run_checker(plan, package)
            cited_plan = plan.replace("Cites: #585", "Cites: D001")
            cited_result = self.run_checker(cited_plan, package)

        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("D001 (stated) is cited by no step", result.stdout)
        self.assertEqual(cited_result.returncode, 0, cited_result.stdout + cited_result.stderr)

    def test_unique_step_numbers_pass(self):
        plan = (
            "### Wave 1\n"
            + step(1, "first", "first.md")
            + "### Wave 2\n"
            + step(2, "second", "second.md", requires="1")
        )

        result = self.run_checker(plan)

        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("ok: 2 steps in 2 waves", result.stdout)


if __name__ == "__main__":
    unittest.main()
