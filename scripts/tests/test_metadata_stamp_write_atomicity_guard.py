import sys, unittest

sys.path.insert(0, "scripts")
from metadata_stamp_write_atomicity_guard import Write, validate


def base(**kw):
    d = dict(record_id="rec-1")
    d.update(kw)
    return Write(**d)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([base()]), [])

    def test_torn_write_accepted(self):
        self.assertTrue(
            any(
                "partial stamp write" in x
                for x in validate([base(bytes_written=10, torn_write_accepted=True)])
            )
        )

    def test_torn_write_rejected_ok(self):
        self.assertEqual(validate([base(bytes_written=10)]), [])

    def test_readback_mismatch(self):
        self.assertTrue(
            any(
                "digest mismatch" in x
                for x in validate([base(readback_digest_matches=False)])
            )
        )

    def test_concurrent_unordered(self):
        self.assertTrue(
            any(
                "concurrent" in x
                for x in validate([base(concurrent_writers=3, epoch_ordered=False)])
            )
        )

    def test_acked_before_durable(self):
        self.assertTrue(
            any(
                "before durable" in x
                for x in validate([base(acked_before_durable=True)])
            )
        )

    def test_epoch_rollback(self):
        self.assertTrue(
            any("rolled back" in x for x in validate([base(epoch=1, previous_epoch=2)]))
        )

    def test_invalid_byte_counts(self):
        self.assertTrue(any("invalid" in x for x in validate([base(bytes_expected=0)])))


if __name__ == "__main__":
    unittest.main()
