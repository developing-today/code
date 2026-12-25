import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from id_e2e_nightly_retry_mask_guard import validate_retries


def case(**kw):
    d = {
        "case": "login",
        "seed": 42,
        "max_retries": 2,
        "attempts": 1,
        "outcome": "pass",
    }
    d.update(kw)
    return d


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate_retries([case()]), [])

    def test_flake_recorded_ok(self):
        self.assertEqual(validate_retries([case(attempts=2, flake_recorded=True)]), [])

    def test_masked_flake(self):
        self.assertTrue(any("flake" in x for x in validate_retries([case(attempts=2)])))

    def test_retry_cap(self):
        self.assertTrue(
            any("over cap" in x for x in validate_retries([case(max_retries=5)]))
        )

    def test_attempts_exceed(self):
        self.assertTrue(
            any(
                "exceed" in x
                for x in validate_retries([case(attempts=4, flake_recorded=True)])
            )
        )

    def test_no_seed(self):
        self.assertTrue(any("seed" in x for x in validate_retries([case(seed=None)])))

    def test_fail_not_exhausted(self):
        self.assertTrue(
            any(
                "exhausting" in x
                for x in validate_retries([case(outcome="fail", attempts=1)])
            )
        )

    def test_empty(self):
        self.assertTrue(any("no e2e" in x for x in validate_retries([])))


if __name__ == "__main__":
    unittest.main()
