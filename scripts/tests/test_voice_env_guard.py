import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from voice_env_guard import *
import voice_env_guard


class T(unittest.TestCase):
    def test_0(self):
        self.assertEqual(bool(event_ok("push", "refs/heads/main")), True)

    def test_1(self):
        self.assertEqual(bool(event_ok("workflow_dispatch", "refs/heads/main")), True)

    def test_2(self):
        self.assertEqual(bool(event_ok("push", "refs/heads/dev")), False)

    def test_3(self):
        self.assertEqual(bool(event_ok("pull_request", "refs/heads/main")), False)

    def test_4(self):
        self.assertEqual(
            bool(classify_read(404, ENVIRONMENTS[0])[0] == "missing"), True
        )

    def test_5(self):
        self.assertEqual(bool(classify_read(403, ENVIRONMENTS[0])[0] == "auth"), True)

    def test_6(self):
        self.assertEqual(bool(classify_read(200, "nope")[0] == "error"), True)

    def test_7(self):
        self.assertEqual(
            bool(
                release_verdict("push", "refs/heads/main", 200, ENVIRONMENTS[1])
                == "proceed"
            ),
            True,
        )


if __name__ == "__main__":
    unittest.main()
