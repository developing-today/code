import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from membrane_revocation import Membrane


def build():
    m = Membrane()
    m.register("grant")
    m.derive("grant", "pane", mode="embed")
    m.derive("pane", "tool", mode="bridge")
    m.derive("grant", "lib", mode="integrate")
    m.register("other")
    return m


class T(unittest.TestCase):
    def test_transitive_revoke_all_modes(self):
        m = build()
        self.assertEqual(m.revoke("grant"), ["grant", "lib", "pane", "tool"])
        self.assertEqual(m.live_handles(), ["other"])

    def test_subtree_revoke_leaves_siblings(self):
        m = build()
        m.revoke("pane")
        self.assertFalse(m.is_live("tool"))
        self.assertTrue(m.is_live("lib"))
        self.assertTrue(m.is_live("grant"))

    def test_revoke_idempotent(self):
        m = build()
        m.revoke("grant")
        self.assertEqual(m.revoke("grant"), [])

    def test_unknown_root_revokes_nothing(self):
        m = build()
        with self.assertRaises(ValueError):
            m.revoke("nope")
        self.assertTrue(m.is_live("tool"))

    def test_derive_from_revoked_refused(self):
        m = build()
        m.revoke("pane")
        with self.assertRaises(ValueError):
            m.derive("tool", "new")

    def test_duplicate_unknown_parent_bad_mode(self):
        m = build()
        with self.assertRaises(ValueError):
            m.register("grant")
        with self.assertRaises(ValueError):
            m.derive("ghost", "x")
        with self.assertRaises(ValueError):
            m.register("y", mode="teleport")

    def test_closure_and_unknown_liveness(self):
        m = build()
        self.assertEqual(m.closure("grant"), ["grant", "lib", "pane", "tool"])
        self.assertFalse(m.is_live("ghost"))


if __name__ == "__main__":
    unittest.main()
