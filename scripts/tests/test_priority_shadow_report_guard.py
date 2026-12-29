import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from priority_shadow_report_guard import *


class T(unittest.TestCase):
    def test_0(self):
        self.assertEqual(judge_shadow({"a": "high"}, {"a": "high"})[0], "agree")

    def test_1(self):
        self.assertEqual(judge_shadow({"a": "high"}, {"a": "low"})[0], "divergent")

    def test_2(self):
        self.assertEqual(judge_shadow({"a": None}, {"a": "low"})[0], "divergent")

    def test_3(self):
        self.assertEqual(judge_shadow({"a": "high"}, {})[0], "divergent")

    def test_4(self):
        self.assertEqual(judge_shadow({}, {}, mutated=True)[0], "mutating")

    def test_5(self):
        self.assertEqual(cutover_gate(False, True)[0], "blocked")

    def test_6(self):
        self.assertEqual(cutover_gate(True, False)[0], "blocked")

    def test_7(self):
        self.assertEqual(cutover_gate(True, True)[0], "ok")


if __name__ == "__main__":
    unittest.main()
