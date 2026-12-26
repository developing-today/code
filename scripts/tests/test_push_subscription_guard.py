import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from push_subscription_guard import *
import push_subscription_guard


class T(unittest.TestCase):
    def test_0(self):
        self.assertEqual(bool(judge(0, 3, 9)[0] == "dark"), True)

    def test_1(self):
        self.assertEqual(bool(judge(0, 0, 99)[0] == "ok"), True)

    def test_2(self):
        self.assertEqual(bool(judge(1, 2, 8)[0] == "dark"), True)

    def test_3(self):
        self.assertEqual(bool(judge(1, 2, 7)[0] == "ok"), True)

    def test_4(self):
        self.assertEqual(bool(judge(2, 1, None)[0] == "dark"), True)

    def test_5(self):
        self.assertEqual(
            bool(
                after_send_outcome("gone", 1) == (0, after_send_outcome("gone", 1)[1])
                and bool(after_send_outcome("gone", 1)[1])
            ),
            True,
        )

    def test_6(self):
        self.assertEqual(bool(after_send_outcome("gone", 3) == (2, "")), True)

    def test_7(self):
        self.assertEqual(bool(after_send_outcome("sent", 1) == (1, "")), True)


if __name__ == "__main__":
    unittest.main()
