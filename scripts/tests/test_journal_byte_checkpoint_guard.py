import sys, unittest

sys.path.insert(0, "scripts")
from journal_byte_checkpoint_guard import (
    JournalByteCheckpointGuardSlice,
    validate,
    _sound,
)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([_sound()]), [])

    def test_missing_event_limit_preserved(self):
        self.assertTrue(
            any(
                "default checkpoint_every event l" in x
                for x in validate(
                    [
                        JournalByteCheckpointGuardSlice(
                            "x",
                            event_limit_preserved=False,
                            soft_byte_trigger=True,
                            measured_basis=True,
                            atomic_snapshot=True,
                            failure_keeps_journal=True,
                            hard_cap_unchanged=True,
                            durability_unchanged=True,
                            no_silent_discard=True,
                        )
                    ]
                )
            )
        )

    def test_missing_soft_byte_trigger(self):
        self.assertTrue(
            any(
                "earlier soft journal-byte trigge" in x
                for x in validate(
                    [
                        JournalByteCheckpointGuardSlice(
                            "x",
                            event_limit_preserved=True,
                            soft_byte_trigger=False,
                            measured_basis=True,
                            atomic_snapshot=True,
                            failure_keeps_journal=True,
                            hard_cap_unchanged=True,
                            durability_unchanged=True,
                            no_silent_discard=True,
                        )
                    ]
                )
            )
        )

    def test_missing_measured_basis(self):
        self.assertTrue(
            any(
                "soft target selected from named " in x
                for x in validate(
                    [
                        JournalByteCheckpointGuardSlice(
                            "x",
                            event_limit_preserved=True,
                            soft_byte_trigger=True,
                            measured_basis=False,
                            atomic_snapshot=True,
                            failure_keeps_journal=True,
                            hard_cap_unchanged=True,
                            durability_unchanged=True,
                            no_silent_discard=True,
                        )
                    ]
                )
            )
        )

    def test_missing_atomic_snapshot(self):
        self.assertTrue(
            any(
                "snapshot probe and atomic replac" in x
                for x in validate(
                    [
                        JournalByteCheckpointGuardSlice(
                            "x",
                            event_limit_preserved=True,
                            soft_byte_trigger=True,
                            measured_basis=True,
                            atomic_snapshot=False,
                            failure_keeps_journal=True,
                            hard_cap_unchanged=True,
                            durability_unchanged=True,
                            no_silent_discard=True,
                        )
                    ]
                )
            )
        )

    def test_missing_failure_keeps_journal(self):
        self.assertTrue(
            any(
                "snapshot failure keeps previous " in x
                for x in validate(
                    [
                        JournalByteCheckpointGuardSlice(
                            "x",
                            event_limit_preserved=True,
                            soft_byte_trigger=True,
                            measured_basis=True,
                            atomic_snapshot=True,
                            failure_keeps_journal=False,
                            hard_cap_unchanged=True,
                            durability_unchanged=True,
                            no_silent_discard=True,
                        )
                    ]
                )
            )
        )

    def test_missing_hard_cap_unchanged(self):
        self.assertTrue(
            any(
                "no append beyond unchanged 64 Mi" in x
                for x in validate(
                    [
                        JournalByteCheckpointGuardSlice(
                            "x",
                            event_limit_preserved=True,
                            soft_byte_trigger=True,
                            measured_basis=True,
                            atomic_snapshot=True,
                            failure_keeps_journal=True,
                            hard_cap_unchanged=False,
                            durability_unchanged=True,
                            no_silent_discard=True,
                        )
                    ]
                )
            )
        )

    def test_duplicate(self):
        self.assertTrue(validate([_sound(), _sound()]))


if __name__ == "__main__":
    unittest.main()
