import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from hardware_shell_outline_guard import evaluate, PRINCIPLES, SHELL_DUTIES

G = {
    "v2_design_written": True,
    "v2_questions_answered_or_deferred": True,
    "duties": sorted(SHELL_DUTIES),
    "same_contract": True,
    "principles": sorted(PRINCIPLES),
    "non_goals": ["x"],
    "open_questions": ["q"],
    "drew_questions_listed": True,
    "followups_as_prose_only": False,
    "sibling_iterations_linked": True,
}


class T(unittest.TestCase):
    def test_clean(self):
        self.assertEqual(evaluate(G), [])

    def test_entry_unmet(self):
        self.assertTrue(
            any("entry" in x for x in evaluate({**G, "v2_design_written": False}))
        )

    def test_missing_duty(self):
        self.assertTrue(
            any("duties" in x for x in evaluate({**G, "duties": ["join-world"]}))
        )

    def test_not_same_contract(self):
        self.assertTrue(
            any("contract" in x for x in evaluate({**G, "same_contract": False}))
        )

    def test_missing_principle(self):
        self.assertTrue(
            any(
                "principles" in x
                for x in evaluate({**G, "principles": ["local-first"]})
            )
        )

    def test_no_non_goals(self):
        self.assertTrue(any("non-goals" in x for x in evaluate({**G, "non_goals": []})))

    def test_prose_followups(self):
        self.assertTrue(
            any("prose" in x for x in evaluate({**G, "followups_as_prose_only": True}))
        )

    def test_dissolved_needs_note(self):
        self.assertTrue(
            any("drop" in x for x in evaluate({"dissolved_into_previous": True}))
        )


if __name__ == "__main__":
    unittest.main()
