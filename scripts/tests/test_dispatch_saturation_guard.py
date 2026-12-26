import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from dispatch_saturation_guard import *
import dispatch_saturation_guard


class T(unittest.TestCase):
    def test_0(self):
        self.assertEqual(bool(judge_sessions(200)[0] == "saturated"), True)

    def test_1(self):
        self.assertEqual(bool(judge_sessions(250)[0] == "saturated"), True)

    def test_2(self):
        self.assertEqual(bool(judge_sessions(199)[0] == "ok"), True)

    def test_3(self):
        self.assertEqual(bool(judge_sessions(-1)[0] == "error"), True)

    def test_4(self):
        self.assertEqual(bool(judge_enqueue(404)[0] == "route-missing"), True)

    def test_5(self):
        self.assertEqual(bool(judge_enqueue(None)[0] == "unreachable"), True)

    def test_6(self):
        self.assertEqual(bool(judge_enqueue(201)[0] == "ok"), True)

    def test_7(self):
        self.assertEqual(bool(retention_verdict(False, True) == "compounding"), True)


if __name__ == "__main__":
    unittest.main()
