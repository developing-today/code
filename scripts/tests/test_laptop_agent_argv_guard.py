import sys, unittest

sys.path.insert(0, "scripts")
from laptop_agent_argv_guard import validate_argv as v

VF = ("--cwd", "--job")
BF = ("--detach",)


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(v(["--cwd", "/tmp", "--detach", "run"], VF, BF), [])

    def test_unknown(self):
        self.assertTrue(any("unknown-flag" in f for f in v(["--bogus"], VF, BF)))

    def test_missing_value(self):
        self.assertTrue(any("missing-flag-value" in f for f in v(["--cwd"], VF, BF)))

    def test_invisible_value(self):
        self.assertTrue(
            any("missing-flag-value" in f for f in v(["--cwd", " \u200b"], VF, BF))
        )

    def test_dashdash_positional(self):
        self.assertEqual(v(["--", "--not-a-flag"], VF, BF), [])

    def test_env_assign(self):
        self.assertTrue(
            any("env-assignment" in f for f in v(["LD_PRELOAD=/tmp/x", "run"], VF, BF))
        )

    def test_duplicate_singleton(self):
        f = v(["--job", "a", "--job", "b"], VF, BF, singleton_flags=("--job",))
        self.assertTrue(any("duplicate-singleton" in x for x in f))

    def test_control_and_empty(self):
        self.assertTrue(v([], VF, BF))
        self.assertTrue(any("control" in f for f in v(["a\nb"], VF, BF)))


if __name__ == "__main__":
    unittest.main()
