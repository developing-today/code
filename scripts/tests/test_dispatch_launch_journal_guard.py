import sys, unittest
sys.path.insert(0, 'scripts')
from dispatch_launch_journal_guard import Receipt, validate


def base(**kw):
    d = dict(launch_id='launch-1')
    d.update(kw)
    return Receipt(**d)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([base()]), [])

    def test_missing_receipt(self):
        self.assertTrue(any('without journal receipt' in x
                            for x in validate([base(receipt_written=False)])))

    def test_missing_binding(self):
        self.assertTrue(any('binding' in x
                            for x in validate([base(session_id='')])))

    def test_failed_journaled_success(self):
        self.assertTrue(any('journaled as' in x for x in validate(
            [base(launch_outcome='failed')])))

    def test_stale_presented_fresh(self):
        self.assertTrue(any('stale receipt' in x
                            for x in validate([base(age_s=99999)])))

    def test_stale_not_presented_fresh_ok(self):
        self.assertEqual(validate([base(age_s=99999,
                                        presented_fresh=False)]), [])

    def test_duplicate_receipt(self):
        self.assertTrue(any('duplicate' in x
                            for x in validate([base(), base()])))

    def test_negative_age(self):
        self.assertTrue(any('negative' in x
                            for x in validate([base(age_s=-1)])))


if __name__ == '__main__':
    unittest.main()
