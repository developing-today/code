import sys, unittest

sys.path.insert(0, "scripts")
import boot_bind_retry_guard as g


class T(unittest.TestCase):
    def v(self, **k):
        return g.validate({**g.GOOD, **k})

    def test_good(self):
        self.assertEqual(self.v(), [])

    def test_early(self):
        self.assertEqual(self.v(address_assigned=False), ["bound-before-address"])

    def test_any(self):
        self.assertEqual(self.v(bind_addr="0.0.0.0"), ["bind-any-fallback"])

    def test_max(self):
        self.assertEqual(self.v(max_attempts=999), ["max-attempts-unbounded"])

    def test_over(self):
        self.assertEqual(self.v(attempts=31), ["attempts-over-bound"])

    def test_backoff(self):
        self.assertEqual(self.v(backoff_s=0), ["backoff-unbounded"])

    def test_ready(self):
        self.assertEqual(self.v(bound=False), ["readiness-before-bind"])

    def test_exhausted(self):
        self.assertEqual(
            self.v(
                bound=False, readiness_reported=False, attempts=30, failure_named=False
            ),
            ["exhausted-unnamed"],
        )


if __name__ == "__main__":
    unittest.main()
