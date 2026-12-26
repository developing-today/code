import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from parked_revalidation_guard import *
import parked_revalidation_guard


class T(unittest.TestCase):
    def test_0(self):
        self.assertEqual(
            bool(judge("observe_only", "task_terminal", True)[0] == "stranded"), True
        )

    def test_1(self):
        self.assertEqual(
            bool(judge("enabled", "task_terminal", True)[0] == "release"), True
        )

    def test_2(self):
        self.assertEqual(
            bool(judge("enabled", "task_status", False)[0] == "parked"), True
        )

    def test_3(self):
        self.assertEqual(
            bool(judge("enabled", "person_answer", True)[0] == "awaiting-person"), True
        )

    def test_4(self):
        self.assertEqual(
            bool(judge("observe_only", "person_answer", True)[0] == "awaiting-person"),
            True,
        )

    def test_5(self):
        self.assertEqual(bool(judge("enabled", "bogus", True)[0] == "parked"), True)

    def test_6(self):
        self.assertEqual(
            bool(
                sweep_verdict(
                    "enabled", [{"condition": "event_seen", "satisfied": True}]
                )
                == "ok"
            ),
            True,
        )

    def test_7(self):
        self.assertEqual(
            bool(
                sweep_verdict(
                    "observe_only",
                    [
                        {"condition": "event_seen", "satisfied": True},
                        {"condition": "task_terminal", "satisfied": True},
                    ],
                )
                == "stranded:2"
            ),
            True,
        )


if __name__ == "__main__":
    unittest.main()
