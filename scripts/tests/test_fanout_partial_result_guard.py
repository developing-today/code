import sys, unittest

sys.path.insert(0, "scripts")
from fanout_partial_result_guard import FanoutReport, coverage, expected_depth, validate


def base(**kw):
    d = dict(aggregator="agg")
    d.update(kw)
    return FanoutReport(**d)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([base()]), [])

    def test_sound_partial(self):
        self.assertEqual(
            validate(
                [
                    base(
                        responded_leaves=80,
                        partial=True,
                        coverage_ratio=0.8,
                        missing_leaves=20,
                        authoritative=False,
                        elapsed_ms=500.0,
                    )
                ]
            ),
            [],
        )

    def test_incomplete_served_as_complete(self):
        self.assertTrue(
            any(
                "partial not reported" in x
                for x in validate([base(responded_leaves=80, coverage_ratio=0.8)])
            )
        )

    def test_coverage_telemetry_missing(self):
        self.assertTrue(
            any("telemetry missing" in x for x in validate([base(coverage_ratio=None)]))
        )

    def test_coverage_ratio_mismatch(self):
        self.assertTrue(
            any(
                "does not match" in x
                for x in validate(
                    [
                        base(
                            responded_leaves=80,
                            partial=True,
                            coverage_ratio=0.95,
                            authoritative=False,
                        )
                    ]
                )
            )
        )

    def test_deadline_exceeded(self):
        self.assertTrue(
            any("exceeded deadline" in x for x in validate([base(elapsed_ms=900.0)]))
        )

    def test_partial_authoritative_and_unnamed(self):
        findings = validate(
            [
                base(
                    responded_leaves=80,
                    partial=True,
                    coverage_ratio=0.8,
                    stragglers_named=False,
                )
            ]
        )
        self.assertTrue(any("authoritative" in x for x in findings))
        self.assertTrue(any("stragglers" in x for x in findings))

    def test_depth_and_coverage_helpers(self):
        self.assertEqual(expected_depth(100, 10), 2)
        self.assertEqual(expected_depth(101, 10), 3)
        self.assertEqual(expected_depth(1, 10), 0)
        self.assertEqual(coverage(base(responded_leaves=25)), 0.25)
        self.assertTrue(any("depth" in x for x in validate([base(depth=3)])))


if __name__ == "__main__":
    unittest.main()
