import copy, sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from public_mirror_allowlist_guard import GOOD, validate


class T(unittest.TestCase):
    def bad(self, mut):
        r = copy.deepcopy(GOOD)
        mut(r)
        self.assertTrue(validate(r), r)

    def test_good(self):
        self.assertEqual(validate(GOOD), [])

    def test_default_allow(self):
        self.bad(lambda r: r.update(default="allow"))

    def test_empty_allowlist(self):
        self.bad(lambda r: r.update(allowlist=[]))

    def test_wildcard_op(self):
        self.bad(lambda r: r["allowlist"][0].update(operation="*"))

    def test_wildcard_fields(self):
        self.bad(lambda r: r["allowlist"][0].update(fields=["*"]))

    def test_private_field(self):
        self.bad(lambda r: r["allowlist"][0].update(fields=["email"]))

    def test_no_review(self):
        self.bad(lambda r: r["allowlist"][0].update(review_at=None))

    def test_after_revoke(self):
        self.bad(
            lambda r: r["allowlist"][0].update(revoked=True, mirrored_after_revoke=True)
        )

    def test_unlisted(self):
        self.bad(lambda r: r.update(mirrored_unlisted=True))


if __name__ == "__main__":
    unittest.main()
