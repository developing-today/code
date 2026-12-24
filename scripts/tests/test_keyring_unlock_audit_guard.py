import sys, unittest
sys.path.insert(0, 'scripts')
from keyring_unlock_audit_guard import Audit, validate


def base(**kw):
    d = dict(keyring='login', attempts_recorded=2, attempts_total=2,
             sequence_gapless=True, consecutive_failures=0,
             failure_alerted=False, consumers_notified=True,
             plaintext_in_record=False)
    d.update(kw)
    return Audit(**d)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([base()]), [])

    def test_unrecorded_attempts(self):
        self.assertTrue(any('unrecorded' in x
                            for x in validate([base(attempts_recorded=1)])))

    def test_sequence_gaps(self):
        self.assertTrue(any('gaps' in x
                            for x in validate([base(sequence_gapless=False)])))

    def test_failures_unalerted(self):
        self.assertTrue(any('must alert' in x
                            for x in validate([base(consecutive_failures=4)])))

    def test_failures_alerted_ok(self):
        self.assertEqual(validate([base(consecutive_failures=4,
                                        failure_alerted=True)]), [])

    def test_consumers_not_notified(self):
        self.assertTrue(any('notified' in x
                            for x in validate([base(consumers_notified=False)])))

    def test_plaintext_in_record(self):
        self.assertTrue(any('plaintext' in x
                            for x in validate([base(plaintext_in_record=True)])))

    def test_negative_counts(self):
        self.assertTrue(any('negative' in x
                            for x in validate([base(attempts_total=-1)])))


if __name__ == '__main__':
    unittest.main()
