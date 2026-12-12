"""Boundary tests for plan_check (#23676)."""

from pathlib import Path
import tempfile
import unittest

from plan_check import parse, problems


STEP = """{n}. **Step {n}**
   - Tier: x
   - Goal: x
   - Enables: x
   - Requires: {requires}
   - Files: `f{n}.py`
   - Cites: none
   - Test first: x
   - Done when: `true`
   - Size: S
"""


def plan(*waves):
    return "\n".join(
        f"### Wave {wave}\n\n" + STEP.format(n=n, requires=requires)
        for wave, n, requires in waves
    )


class PlanCheckTests(unittest.TestCase):
    def test_wave_zero_steps_are_checked(self):
        steps = parse(plan((0, 1, "none"), (1, 2, "1")))
        self.assertEqual([step["number"] for step in steps], [1, 2])
        self.assertEqual(problems(steps, None), [])

    def test_bogus_package_directory_is_a_problem(self):
        steps = parse(plan((1, 1, "none")))
        with tempfile.TemporaryDirectory() as directory:
            missing = str(Path(directory) / "no-such-package")
            self.assertTrue(
                any("decisions/" in problem
                    for problem in problems(steps, missing))
            )
            bare = Path(directory) / "bare"
            bare.mkdir()
            self.assertTrue(
                any("decisions/" in problem
                    for problem in problems(steps, str(bare)))
            )

    def test_uncited_confirmed_decision_is_reported(self):
        steps = parse(plan((1, 1, "none")))
        with tempfile.TemporaryDirectory() as directory:
            decisions = Path(directory) / "decisions"
            decisions.mkdir()
            (decisions / "D9-thing.md").write_text("- Source: stated\n")
            self.assertEqual(
                problems(steps, directory),
                ["D9 (stated) is cited by no step"],
            )


if __name__ == "__main__":
    unittest.main()
