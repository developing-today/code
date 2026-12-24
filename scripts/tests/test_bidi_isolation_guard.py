import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from bidi_isolation_guard import *


class T(unittest.TestCase):
    def test_0(self):
        self.assertEqual(bool(judge_user_text("plain")[0] == "ok"), True)

    def test_1(self):
        self.assertEqual(bool(judge_user_text("a\u202eb")[0] == "trojan-source"), True)

    def test_2(self):
        self.assertEqual(bool(judge_user_text("a\u202ab")[0] == "trojan-source"), True)

    def test_3(self):
        self.assertEqual(bool(judge_user_text("\u2068abc")[0] == "unbalanced"), True)

    def test_4(self):
        self.assertEqual(bool(judge_user_text("abc\u2069")[0] == "unbalanced"), True)

    def test_5(self):
        self.assertEqual(bool(judge_user_text("\u2066abc\u2069")[0] == "ok"), True)

    def test_6(self):
        self.assertEqual(
            bool(judge_embedding("rtl", "ltr", False)[0] == "unisolated"), True
        )

    def test_7(self):
        self.assertEqual(bool(judge_embedding("rtl", "ltr", True)[0] == "ok"), True)


if __name__ == "__main__":
    unittest.main()
