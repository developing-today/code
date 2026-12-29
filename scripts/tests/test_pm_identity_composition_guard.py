import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pm_identity_composition_guard import Composition, validate


def make(**kw):
    base = dict(comp_id="c1")
    base.update(kw)
    return Composition(**base)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([make()]), [])

    def test_repo_composition(self):
        self.assertTrue(validate([make(browser_oauth_from_repo_composition=False)]))

    def test_test_double(self):
        self.assertTrue(validate([make(test_double_in_production=True)]))

    def test_unauthenticated(self):
        self.assertTrue(validate([make(unauthenticated_gets_data=True)]))

    def test_no_live_roles(self):
        self.assertTrue(validate([make(no_live_roles_gets_data=True)]))

    def test_revocation(self):
        self.assertTrue(validate([make(revocation_within_one_request=False)]))

    def test_jurisdiction(self):
        self.assertTrue(validate([make(jurisdiction="moon")]))

    def test_fails_closed(self):
        self.assertTrue(validate([make(unresolvable_jurisdiction_fails_closed=False)]))


if __name__ == "__main__":
    unittest.main()
