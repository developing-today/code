import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from ledger_continuation_reconcile_guard import *


class T(unittest.TestCase):
    def test_0(self):
        self.assertEqual(bool(judge_target(2500, False, True)[0] == "ceilinged"), True)

    def test_1(self):
        self.assertEqual(bool(judge_target(2499, False, True)[0] == "ok"), True)

    def test_2(self):
        self.assertEqual(bool(judge_target(10, True, False)[0] == "unlinked"), True)

    def test_3(self):
        self.assertEqual(bool(judge_target(2500, True, True)[0] == "ceilinged"), True)

    def test_4(self):
        self.assertEqual(bool(reconcile([1, 2], [1], [2]) == []), True)

    def test_5(self):
        self.assertEqual(bool(len(reconcile([1, 2], [1], [1])) == 2), True)

    def test_6(self):
        self.assertEqual(bool(judge_resume(14206, 14206, True)[0] == "ok"), True)

    def test_7(self):
        self.assertEqual(
            bool(judge_resume(14206, 14207, True)[0] == "wrong-packet"), True
        )


if __name__ == "__main__":
    unittest.main()
