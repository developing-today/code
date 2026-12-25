import sys, unittest

sys.path.insert(0, "scripts")
from pm_projection_staleness_guard import check_projection, _good


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(check_projection(_good()), [])

    def test_bad_0(self):
        r = _good()
        r.pop("source_watermark")
        self.assertTrue(check_projection(r), "missing watermark")

    def test_bad_1(self):
        r = _good()
        r["lag_seconds"] = None
        self.assertTrue(check_projection(r), "unmeasured lag")

    def test_bad_2(self):
        r = _good()
        r["lag_seconds"] = 9999
        r["presented_as_fresh"] = False
        r["direction_enabled"] = False
        self.assertTrue(check_projection(r), "lag unnamed")

    def test_bad_3(self):
        r = _good()
        r["lag_seconds"] = 9999
        r["stale_banner"] = True
        r["direction_enabled"] = False
        self.assertTrue(check_projection(r), "stale as fresh")

    def test_bad_4(self):
        r = _good()
        r["lag_seconds"] = 9999
        r["stale_banner"] = True
        r["presented_as_fresh"] = False
        self.assertTrue(check_projection(r), "direction on stale")

    def test_bad_5(self):
        r = _good()
        r["writer"] = "board"
        self.assertTrue(check_projection(r), "wrong writer")

    def test_bad_6(self):
        r = _good()
        r.pop("rebuild_receipt")
        self.assertTrue(check_projection(r), "no receipt")


if __name__ == "__main__":
    unittest.main()
