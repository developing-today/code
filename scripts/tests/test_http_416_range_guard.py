import sys, unittest

sys.path.insert(0, "scripts")
from http_416_range_guard import RangeResponse, RangeSpec, validate


def base(**kw):
    d = dict(handler="download", ranges=(RangeSpec(first=2000),))
    d.update(kw)
    return RangeResponse(**d)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([base()]), [])

    def test_missing_content_range(self):
        self.assertTrue(
            any(
                "without Content-Range" in x
                for x in validate([base(content_range=None)])
            )
        )

    def test_wrong_complete_length(self):
        self.assertTrue(
            any(
                "complete-length" in x
                for x in validate([base(content_range="bytes */999")])
            )
        )

    def test_malformed_content_range(self):
        self.assertTrue(
            any(
                "is not bytes" in x
                for x in validate([base(content_range="bytes 0-99/1000")])
            )
        )

    def test_unsatisfiable_not_416(self):
        self.assertTrue(any("not 416" in x for x in validate([base(status=206)])))

    def test_416_but_satisfiable(self):
        self.assertTrue(
            any(
                "satisfiable" in x
                for x in validate([base(ranges=(RangeSpec(first=0, last=99),))])
            )
        )

    def test_zero_suffix_unsatisfiable(self):
        self.assertEqual(validate([base(ranges=(RangeSpec(suffix=0),))]), [])

    def test_overlap_burst_bounded(self):
        ranges = tuple(RangeSpec(first=i, last=900) for i in range(6))
        self.assertTrue(
            any("overlapping" in x for x in validate([base(status=206, ranges=ranges)]))
        )


if __name__ == "__main__":
    unittest.main()
