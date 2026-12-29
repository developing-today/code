import sys, unittest

sys.path.insert(0, "scripts")
from pg_stat_io_dashboard import evaluate, hit_ratio, dashboard_panels

ROW = dict(
    backend_type="client backend",
    object="relation",
    context="normal",
    reads=10,
    hits=990,
    writes=0,
    evictions=0,
    fsyncs=0,
    read_time=1.0,
    write_time=0.0,
)


class T(unittest.TestCase):
    def test_hit_ratio(self):
        self.assertAlmostEqual(hit_ratio(ROW), 0.99)

    def test_hit_ratio_none(self):
        self.assertIsNone(hit_ratio({**ROW, "reads": 0, "hits": 0}))

    def test_healthy(self):
        self.assertEqual(evaluate([ROW]), [])

    def test_low_normal_hit_ratio(self):
        f = evaluate([{**ROW, "reads": 500, "hits": 500}])
        self.assertTrue(any("hit ratio" in m for _, m in f))

    def test_bulkread_low_ratio_ok(self):
        self.assertEqual(
            evaluate([{**ROW, "context": "bulkread", "reads": 500, "hits": 500}]), []
        )

    def test_temp_spill(self):
        f = evaluate([ROW], temp_files=3, temp_bytes=10**9)
        self.assertTrue(any("temp spill" in m for _, m in f))

    def test_timing_gate_no_measurement(self):
        f = evaluate([ROW], track_io_timing=True)
        self.assertEqual(f[0][0], "error")

    def test_timing_gate_over_budget(self):
        f = evaluate([ROW], track_io_timing=True, pg_test_timing_ns=500)
        self.assertEqual(f[0][0], "error")

    def test_panels(self):
        self.assertEqual(len(dashboard_panels()), 5)


if __name__ == "__main__":
    unittest.main()
