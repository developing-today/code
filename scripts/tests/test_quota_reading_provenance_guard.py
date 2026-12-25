import sys, unittest

sys.path.insert(0, "scripts")
from quota_reading_provenance_guard import Reading, validate


def base(**kw):
    d = dict(
        pool="weekly",
        source="producer",
        age_seconds=60.0,
        presented_as_fresh=True,
        fallback_named=False,
        drives_decision=True,
    )
    d.update(kw)
    return Reading(**d)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([base()]), [])

    def test_unknown_age_as_fresh(self):
        self.assertTrue(
            any("unknown-age" in x for x in validate([base(age_seconds=None)]))
        )

    def test_stale_as_fresh(self):
        self.assertTrue(
            any("stale reading" in x for x in validate([base(age_seconds=7200.0)]))
        )

    def test_silent_fallback(self):
        self.assertTrue(
            any("fallback" in x for x in validate([base(source="fallback")]))
        )

    def test_named_fallback_ok(self):
        self.assertEqual(validate([base(source="fallback", fallback_named=True)]), [])

    def test_unknown_source_decision(self):
        self.assertTrue(
            any("unknown-source" in x for x in validate([base(source="unknown")]))
        )

    def test_unknown_age_decision(self):
        self.assertTrue(
            any(
                "cannot drive" in x
                for x in validate([base(age_seconds=None, presented_as_fresh=False)])
            )
        )

    def test_stale_decision(self):
        self.assertTrue(
            any(
                "cannot drive" in x
                for x in validate([base(age_seconds=7200.0, presented_as_fresh=False)])
            )
        )


if __name__ == "__main__":
    unittest.main()
