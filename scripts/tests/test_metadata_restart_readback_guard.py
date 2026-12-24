import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from metadata_restart_readback_guard import *


class T(unittest.TestCase):
    def test_0(self):
        self.assertEqual(
            bool(judge_wiring("fixture", True)[0] == "not-durable-live"), True
        )

    def test_1(self):
        self.assertEqual(bool(judge_wiring("fixture", False)[0] == "not-durable"), True)

    def test_2(self):
        self.assertEqual(bool(judge_wiring("d1", True)[0] == "ok"), True)

    def test_3(self):
        self.assertEqual(bool(judge_readback({"a": 1}, None)[0] == "data-loss"), True)

    def test_4(self):
        self.assertEqual(
            bool(judge_readback({"a": 1}, {"a": 2})[0] == "diverged"), True
        )

    def test_5(self):
        self.assertEqual(bool(judge_readback({"a": 1}, {"a": 1})[0] == "ok"), True)

    def test_6(self):
        self.assertEqual(bool(judge_insert_failure(False, True)[0] == "healing"), True)

    def test_7(self):
        self.assertEqual(
            bool(judge_insert_failure(False, False)[0] == "silent-loss"), True
        )


if __name__ == "__main__":
    unittest.main()
