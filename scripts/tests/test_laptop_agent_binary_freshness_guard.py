import sys, unittest

sys.path.insert(0, "scripts")
from laptop_agent_binary_freshness_guard import Binary, validate


def base(**kw):
    d = dict(host="amd-6")
    d.update(kw)
    return Binary(**d)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([base()]), [])

    def test_no_version(self):
        self.assertTrue(
            any(
                "does not report its version" in x
                for x in validate([base(reports_version=False)])
            )
        )

    def test_stale_binary(self):
        self.assertTrue(
            any(
                "stale binary" in x for x in validate([base(version_matches_pin=False)])
            )
        )

    def test_capabilities(self):
        self.assertTrue(
            any(
                "capabilities not advertised" in x
                for x in validate([base(required_capabilities_advertised=False)])
            )
        )

    def test_silent_fallback(self):
        self.assertTrue(
            any(
                "silent fallback" in x
                for x in validate([base(silent_legacy_fallback=True)])
            )
        )

    def test_skew_absorbed(self):
        self.assertTrue(
            any(
                "absorbed silently" in x
                for x in validate(
                    [base(version_matches_pin=False, skew_surfaced=False)]
                )
            )
        )

    def test_missing_binary(self):
        self.assertTrue(
            any(
                "fail closed" in x
                for x in validate([base(missing_binary_named_error=False)])
            )
        )

    def test_skew_surfaced_ok(self):
        # skew named + no fallback: only the stale-binary finding, no absorbed finding
        xs = validate([base(version_matches_pin=False, skew_surfaced=True)])
        self.assertFalse(any("absorbed" in x for x in xs))


if __name__ == "__main__":
    unittest.main()
