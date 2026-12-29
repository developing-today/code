import sys, unittest

sys.path.insert(0, "scripts")
from channel_rollback_decision import Announcement, Channel


def ch():
    return Channel(
        accepted_version=5,
        accepted_digest="new",
        accepted_checkpoint="cp5",
        known_digests=frozenset({"new", "old", "newer"}),
        previously_accepted=frozenset({"new", "old"}),
        compatible_checkpoints=frozenset({"cp4"}),
    )


class T(unittest.TestCase):
    def test_old_announcement_cannot_supersede(self):
        c = ch()
        ok, why = c.evaluate(Announcement(5, "old", "cp4", ("targets",), rollback_of=5))
        self.assertFalse(ok)
        self.assertIn("stale", why)
        self.assertEqual(c.accepted_digest, "new")

    def test_rollback_as_new_decision(self):
        c = ch()
        ok, why = c.evaluate(Announcement(6, "old", "cp4", ("targets",), rollback_of=5))
        self.assertTrue(ok)
        self.assertEqual(why, "rollback-decision")
        self.assertEqual(c.accepted_version, 6)

    def test_rollback_must_name_superseded_version(self):
        c = ch()
        ok, _ = c.evaluate(Announcement(6, "old", "cp4", ("targets",)))
        self.assertFalse(ok)

    def test_rollback_checkpoint_must_be_compatible(self):
        c = ch()
        ok, why = c.evaluate(Announcement(6, "old", "cpX", ("targets",), rollback_of=5))
        self.assertFalse(ok)
        self.assertIn("checkpoint", why)

    def test_forward_update(self):
        c = ch()
        ok, why = c.evaluate(Announcement(6, "newer", "cp6", ("targets",)))
        self.assertTrue(ok)
        self.assertEqual(why, "forward")

    def test_unverified_digest_refused(self):
        c = ch()
        ok, _ = c.evaluate(Announcement(6, "mystery", "cp6", ("targets",)))
        self.assertFalse(ok)

    def test_signature_threshold(self):
        c = ch()
        c.threshold = 2
        c.required_roles = ("targets", "snapshot")
        ok, _ = c.evaluate(Announcement(6, "newer", "cp6", ("targets", "targets")))
        self.assertFalse(ok)
        ok, _ = c.evaluate(Announcement(6, "newer", "cp6", ("targets", "snapshot")))
        self.assertTrue(ok)

    def test_refusal_never_mutates(self):
        c = ch()
        c.evaluate(Announcement(9, "old", "bad", ("targets",), rollback_of=5))
        self.assertEqual((c.accepted_version, c.accepted_digest), (5, "new"))


if __name__ == "__main__":
    unittest.main()
