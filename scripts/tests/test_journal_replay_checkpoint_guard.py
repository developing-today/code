import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from journal_replay_checkpoint_guard import validate_samples, derive_cadence


def s(n, d, t):
    q = t / 4
    return {
        "journal_entries": n,
        "checkpoint_distance": d,
        "read_ms": q,
        "decode_ms": q,
        "apply_ms": q,
        "verify_ms": q,
        "total_ms": t,
    }


S = [s(10**6, 10**5, 400), s(10**7, 10**6, 4000), s(10**7, 5 * 10**5, 2000)]


class T(unittest.TestCase):
    def test_samples_ok(self):
        self.assertEqual(validate_samples(S), [])

    def test_range_not_covered(self):
        self.assertTrue(validate_samples([s(10**6, 10**5, 400)]))

    def test_phases_unreconciled(self):
        x = [dict(v) for v in S]
        x[0]["total_ms"] = 9999
        self.assertTrue(validate_samples(x))

    def test_missing_phase(self):
        x = [dict(v) for v in S]
        del x[1]["verify_ms"]
        self.assertTrue(validate_samples(x))

    def test_distance_exceeds_journal(self):
        self.assertTrue(validate_samples(S + [s(10**6, 2 * 10**6, 10)]))

    def test_derive_largest_within_budget(self):
        cadence, f = derive_cadence(S, 2500, 10**7)
        self.assertEqual(cadence, 5 * 10**5)
        self.assertEqual(f, [])

    def test_no_distance_meets_budget(self):
        self.assertIsNone(derive_cadence(S, 100, 10**7)[0])

    def test_extrapolation_refused(self):
        self.assertIsNone(derive_cadence(S, 99999, 10**8)[0])


if __name__ == "__main__":
    unittest.main()
