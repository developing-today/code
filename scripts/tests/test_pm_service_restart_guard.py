import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from pm_service_restart_guard import *


class T(unittest.TestCase):
    def test_0(self):
        self.assertEqual(
            judge_unit("pm-aggregator", "on-failure", "bun a")[0], "unsafe"
        )

    def test_1(self):
        self.assertEqual(judge_unit("pm-dispatch", "always", "bun b")[0], "ok")

    def test_2(self):
        self.assertEqual(judge_unit("pm-aggregator", "always", "")[0], "unsafe")

    def test_3(self):
        self.assertEqual(
            judge_pair(
                {
                    "pm-aggregator": ("always", "bun s"),
                    "pm-dispatch": ("always", "bun s"),
                }
            )[0],
            "unsafe",
        )

    def test_4(self):
        self.assertEqual(
            judge_pair(
                {
                    "pm-aggregator": ("always", "bun a"),
                    "pm-dispatch": ("always", "bun b"),
                }
            )[0],
            "ok",
        )

    def test_5(self):
        self.assertEqual(
            judge_pair({"pm-aggregator": ("always", "bun a")})[0], "unsafe"
        )

    def test_6(self):
        self.assertEqual(judge_sentinel(True, False)[0], "noticed-not-healed")

    def test_7(self):
        self.assertEqual(judge_sentinel(True, True)[0], "ok")


if __name__ == "__main__":
    unittest.main()
