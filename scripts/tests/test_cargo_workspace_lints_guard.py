import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cargo_workspace_lints_guard import Member, WorkspaceLint, validate

LINTS = [
    WorkspaceLint("clippy::all", "warn", -1, True),
    WorkspaceLint("clippy::pedantic", "allow", 0),
    WorkspaceLint("unsafe_code", "forbid", 0),
]


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate(LINTS, [Member("a"), Member("b")]), [])

    def test_missing_opt_in(self):
        self.assertTrue(validate(LINTS, [Member("a", False)]))

    def test_priority_inversion_equal(self):
        bad = [
            WorkspaceLint("clippy::all", "warn", 0, True),
            WorkspaceLint("clippy::pedantic", "allow", 0),
        ]
        self.assertTrue(validate(bad, [Member("a")]))

    def test_priority_inversion_higher(self):
        bad = [
            WorkspaceLint("clippy::all", "deny", 5, True),
            WorkspaceLint("clippy::pedantic", "allow", 0),
        ]
        self.assertTrue(validate(bad, [Member("a")]))

    def test_unknown_level(self):
        self.assertTrue(validate([WorkspaceLint("x", "error")], [Member("a")]))

    def test_duplicate_disagreement(self):
        dup = [WorkspaceLint("x", "warn", 0), WorkspaceLint("x", "deny", 0)]
        self.assertTrue(validate(dup, [Member("a")]))

    def test_silent_local_override(self):
        m = Member("a", local_overrides=(("unsafe_code", "allow", ""),))
        self.assertTrue(validate(LINTS, [m]))

    def test_reasoned_override_ok(self):
        m = Member(
            "a", local_overrides=(("unsafe_code", "allow", "FFI shim, audited"),)
        )
        self.assertEqual(validate(LINTS, [m]), [])


if __name__ == "__main__":
    unittest.main()
