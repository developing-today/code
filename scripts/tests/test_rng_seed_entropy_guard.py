import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rng_seed_entropy_guard import check_seeds

GOOD = {
    "app": "cards",
    "round": 1,
    "seed": (1 << 63) + 7,
    "derivation": ["app", "round", "nonce"],
}


class T(unittest.TestCase):
    def test_good_clean(self):
        self.assertEqual(check_seeds([GOOD]), [])

    def test_zero(self):
        self.assertIn("zero-seed:cards:1", check_seeds([dict(GOOD, seed=0)]))

    def test_low_entropy(self):
        self.assertIn(
            "low-entropy-seed:cards:1:8bits", check_seeds([dict(GOOD, seed=200)])
        )

    def test_reuse_across_apps(self):
        self.assertTrue(
            any(
                x.startswith("seed-reuse:dice:1")
                for x in check_seeds([GOOD, dict(GOOD, app="dice")])
            )
        )

    def test_reuse_across_rounds(self):
        self.assertTrue(
            any(
                x.startswith("seed-reuse:cards:2")
                for x in check_seeds([GOOD, dict(GOOD, round=2)])
            )
        )

    def test_constant(self):
        self.assertIn("constant-seed:cards:1", check_seeds([dict(GOOD, derivation=[])]))

    def test_derivation_binding(self):
        f = check_seeds([dict(GOOD, derivation=["nonce"])])
        self.assertIn("derivation-missing-app:cards:1", f)
        self.assertIn("derivation-missing-round:cards:1", f)

    def test_hex_and_unparsable(self):
        self.assertEqual(check_seeds([dict(GOOD, seed=hex((1 << 63) + 7))]), [])
        self.assertIn("unparsable-seed:cards:1", check_seeds([dict(GOOD, seed="abc")]))


if __name__ == "__main__":
    unittest.main()
