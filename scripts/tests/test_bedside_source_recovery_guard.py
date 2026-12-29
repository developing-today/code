import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from bedside_source_recovery_guard import Candidate, Comparison, dedupe, validate


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([Candidate("c1", "seed")]), [])

    def test_seed_never_labeled_imported(self):
        self.assertTrue(validate([Candidate("c1", "seed", labeled_imported=True)]))
        self.assertEqual(
            validate([Candidate("c1", "imported", labeled_imported=True)]), []
        )

    def test_inaccessible_remains_blocked(self):
        self.assertTrue(
            validate(
                [Candidate("c1", "imported", link_accessible=False, state="recovered")]
            )
        )
        self.assertEqual(
            validate(
                [Candidate("c1", "imported", link_accessible=False, state="blocked")]
            ),
            [],
        )

    def test_uncertain_compatibility_visible(self):
        self.assertTrue(validate([Candidate("c1", "seed", compatibility="probably")]))

    def test_unmeasured_performance_unknown(self):
        self.assertTrue(validate([Candidate("c1", "seed", performance_claimed=True)]))
        self.assertEqual(
            validate(
                [
                    Candidate(
                        "c1",
                        "seed",
                        performance_claimed=True,
                        performance_measured=True,
                    )
                ]
            ),
            [],
        )

    def test_dedupe_preserves_variants(self):
        kept = dedupe(
            [
                Candidate("c1", "imported", variant_id="v1"),
                Candidate("c1", "imported", variant_id="v2"),
                Candidate("c1", "imported", variant_id="v1"),
            ]
        )
        self.assertEqual([c.variant_id for c in kept], ["v1", "v2"])

    def test_separate_constraints_preserved(self):
        comp = Comparison(("a", "b"), (("a", "size"),))
        self.assertTrue(validate([], [comp]))
        comp2 = Comparison(("a", "b"), (("a", "size"), ("b", "budget")))
        self.assertEqual(validate([], [comp2]), [])

    def test_sensitive_omitted_from_exports(self):
        self.assertTrue(validate([], export_contains_sensitive=True))


if __name__ == "__main__":
    unittest.main()
