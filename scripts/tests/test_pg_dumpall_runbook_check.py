import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from pg_dumpall_runbook_check import validate_runbook

GOOD = [
    "pg_dumpall --globals-only --no-role-passwords -f globals.sql",
    "psql -f globals.sql postgres",
    "pg_restore -d app app.dump",
]


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate_runbook(GOOD), [])

    def test_missing_no_role_passwords(self):
        e = validate_runbook(["pg_dumpall --roles-only -f r.sql"])
        self.assertTrue(any("no-role-passwords" in x for x in e))

    def test_scope_flags_exclusive(self):
        e = validate_runbook(
            ["pg_dumpall --globals-only --roles-only --no-role-passwords"]
        )
        self.assertTrue(any("mutually exclusive" in x for x in e))

    def test_tablespaces_scope_ok(self):
        self.assertEqual(
            validate_runbook(["pg_dumpall --tablespaces-only --no-role-passwords"]), []
        )

    def test_restore_without_globals(self):
        e = validate_runbook(["pg_restore -d app app.dump"])
        self.assertTrue(any("no pg_dumpall" in x for x in e))

    def test_replay_after_restore_rejected(self):
        steps = [GOOD[0], GOOD[2], GOOD[1]]
        e = validate_runbook(steps)
        self.assertTrue(any("precede" in x for x in e))

    def test_globals_never_replayed(self):
        e = validate_runbook([GOOD[0], GOOD[2]])
        self.assertTrue(any("never replayed" in x for x in e))


if __name__ == "__main__":
    unittest.main()
