import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
import event_pipeline_hook_drain_guard as g


class T(unittest.TestCase):
    def test_0(self):
        r = dict(g.GOOD)
        r["source"] = "smoke-signal"
        self.assertTrue(g.validate(r), "source")

    def test_1(self):
        r = dict(g.GOOD)
        r["event_id"] = ""
        self.assertTrue(g.validate(r), "event_id")

    def test_2(self):
        r = dict(g.GOOD)
        r["duplicate"] = True
        self.assertTrue(g.validate(r), "duplicate")

    def test_3(self):
        r = dict(g.GOOD)
        r["queue_depth"] = -1
        self.assertTrue(g.validate(r), "queue_depth")

    def test_4(self):
        r = dict(g.GOOD)
        r["drain_batch"] = 0
        self.assertTrue(g.validate(r), "drain_batch")

    def test_5(self):
        r = dict(g.GOOD)
        r["ordering"] = "vibes"
        self.assertTrue(g.validate(r), "ordering")

    def test_6(self):
        r = dict(g.GOOD)
        r["ack_before_persist"] = True
        self.assertTrue(g.validate(r), "ack_before_persist")

    def test_7(self):
        r = dict(g.GOOD)
        r["catchup_gap"] = True
        r["gap_tracked"] = False
        self.assertTrue(g.validate(r), "catchup_gap")


if __name__ == "__main__":
    unittest.main()
