import sys, unittest

sys.path.insert(0, "scripts")
from pm_dispatch_circuit_breaker_guard import Breaker, validate


def base(**kw):
    d = dict(
        endpoint="/v1/sessions",
        consecutive_502=5,
        breaker_open=True,
        half_open_probes=1,
        sync_stale_days=2.0,
        stale_alerted=True,
        recovered=False,
        recovery_probe_success=False,
        retry_after_honored=True,
    )
    d.update(kw)
    return Breaker(**d)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([base()]), [])

    def test_breaker_closed(self):
        self.assertTrue(
            any("breaker must open" in x for x in validate([base(breaker_open=False)]))
        )

    def test_many_probes(self):
        self.assertTrue(
            any("single probe" in x for x in validate([base(half_open_probes=3)]))
        )

    def test_stale_unalerted(self):
        self.assertTrue(
            any("alerted" in x for x in validate([base(stale_alerted=False)]))
        )

    def test_recovered_no_probe(self):
        self.assertTrue(
            any("successful probe" in x for x in validate([base(recovered=True)]))
        )

    def test_retry_after(self):
        self.assertTrue(
            any("Retry-After" in x for x in validate([base(retry_after_honored=False)]))
        )

    def test_negative(self):
        self.assertTrue(
            any("negative" in x for x in validate([base(consecutive_502=-1)]))
        )

    def test_recovered_ok(self):
        self.assertEqual(
            validate(
                [base(recovered=True, recovery_probe_success=True, consecutive_502=0)]
            ),
            [],
        )


if __name__ == "__main__":
    unittest.main()
