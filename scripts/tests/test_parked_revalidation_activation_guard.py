import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from parked_revalidation_activation_guard import *


class T(unittest.TestCase):
    def test_0(self):
        self.assertEqual(
            bool(judge_park("task_terminal", True, "observe_only")[0] == "stranded"),
            True,
        )

    def test_1(self):
        self.assertEqual(
            bool(judge_park("event_seen", True, "enabled")[0] == "release"), True
        )

    def test_2(self):
        self.assertEqual(
            bool(judge_park("person_answer", True, "enabled")[0] == "awaiting-person"),
            True,
        )

    def test_3(self):
        self.assertEqual(
            bool(judge_park("task_status", False, "enabled")[0] == "parked"), True
        )

    def test_4(self):
        self.assertEqual(bool(judge_park("bogus", True, "enabled")[0] == "error"), True)

    def test_5(self):
        self.assertEqual(
            bool(judge_default_setup(False, "enabled")[0] == "broken"), True
        )

    def test_6(self):
        self.assertEqual(
            bool(judge_default_setup(True, "observe_only")[0] == "stranded"), True
        )

    def test_7(self):
        self.assertEqual(bool(judge_default_setup(True, "enabled")[0] == "ok"), True)


if __name__ == "__main__":
    unittest.main()
