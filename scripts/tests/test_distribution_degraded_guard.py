import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from distribution_degraded_guard import *


class T(unittest.TestCase):
    def test_0(self):
        self.assertEqual(judge_response("ok", 10, 100, 5, 60)[0], "ok")

    def test_1(self):
        self.assertEqual(judge_response("degraded", 10, 100)[0], "degraded")

    def test_2(self):
        self.assertEqual(judge_response("unsupported", 0, 100)[0], "unsupported")

    def test_3(self):
        self.assertEqual(judge_response("fine", 10, 100)[0], "untyped")

    def test_4(self):
        self.assertEqual(judge_response("ok", 101, 100)[0], "oversize")

    def test_5(self):
        self.assertEqual(judge_response("ok", 10, None)[0], "unbounded")

    def test_6(self):
        self.assertEqual(judge_response("ok", 10, 100, 61, 60)[0], "stale-as-fresh")

    def test_7(self):
        self.assertEqual(judge_capability(True, False)[0], "invented")


if __name__ == "__main__":
    unittest.main()
