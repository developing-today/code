import copy, sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from typed_claim_revalidation_guard import GOOD, validate


class T(unittest.TestCase):
    def bad(self, mut):
        r = copy.deepcopy(GOOD)
        mut(r)
        self.assertTrue(validate(r), r)

    def test_good(self):
        self.assertEqual(validate(GOOD), [])

    def test_untyped(self):
        self.bad(lambda r: r.update(revalidation="bool"))

    def test_not_atomic(self):
        self.bad(lambda r: r.update(atomic_cas=False))

    def test_version_mismatch(self):
        self.bad(lambda r: r.update(current_version=8))

    def test_no_eligibility(self):
        self.bad(lambda r: r.update(eligibility_rechecked=False))

    def test_ineligible_claimed(self):
        self.bad(lambda r: r.update(state="blocked"))

    def test_fence_flat(self):
        self.bad(lambda r: r.update(fence=7))

    def test_ids_conflated(self):
        self.bad(lambda r: r.update(execution_id="felix"))

    def test_partial_mutation(self):
        self.bad(lambda r: r.update(partial_mutation_on_failure=True))

    def test_deps_unsatisfied(self):
        self.bad(lambda r: r.update(dependencies_satisfied=False))


if __name__ == "__main__":
    unittest.main()
