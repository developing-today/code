import sys, unittest

sys.path.insert(0, "scripts")
from conductor_credential_rotation_guard import Rotation, validate


def base(**kw):
    d = dict(
        identity="fleet-conductor",
        days_to_expiry=30.0,
        expiry_warned=False,
        rotated=True,
        overlap_proven=True,
        old_revoked=True,
        identity_preserved=True,
        borrowed_identity=False,
    )
    d.update(kw)
    return Rotation(**d)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([base()]), [])

    def test_expired_unrotated(self):
        self.assertTrue(
            any(
                "expired without rotation" in x
                for x in validate([base(days_to_expiry=-2.0, rotated=False)])
            )
        )

    def test_expiry_unwarned(self):
        self.assertTrue(
            any(
                "must be warned" in x
                for x in validate([base(days_to_expiry=7.0, rotated=False)])
            )
        )

    def test_expiry_warned_ok(self):
        self.assertEqual(
            validate([base(days_to_expiry=7.0, rotated=False, expiry_warned=True)]), []
        )

    def test_rotation_no_overlap(self):
        self.assertTrue(
            any("overlap proof" in x for x in validate([base(overlap_proven=False)]))
        )

    def test_old_not_revoked(self):
        self.assertTrue(
            any("revoked" in x for x in validate([base(old_revoked=False)]))
        )

    def test_identity_not_preserved(self):
        self.assertTrue(
            any("preserve" in x for x in validate([base(identity_preserved=False)]))
        )

    def test_borrowed_identity(self):
        self.assertTrue(
            any("borrow" in x for x in validate([base(borrowed_identity=True)]))
        )


if __name__ == "__main__":
    unittest.main()
