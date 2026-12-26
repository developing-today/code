import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from queue_cutover_evidence_freshness_guard import validate_evidence


def bundle(**kw):
    d = {
        "produced_at_epoch": 1000,
        "head_sha": "a" * 40,
        "producer": "fleet queue cutover evidence",
        "legs": {"legacy": {"result": "pass"}, "d1": {"result": "pass"}},
        "certified": True,
    }
    d.update(kw)
    return d


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate_evidence(bundle(), 2000, "a" * 40), [])

    def test_stale(self):
        self.assertTrue(
            any(
                "over bound" in x for x in validate_evidence(bundle(), 200000, "a" * 40)
            )
        )

    def test_future(self):
        self.assertTrue(
            any("future" in x for x in validate_evidence(bundle(), 500, "a" * 40))
        )

    def test_head_mismatch(self):
        self.assertTrue(
            any(
                "does not match" in x
                for x in validate_evidence(bundle(), 2000, "b" * 40)
            )
        )

    def test_missing_producer(self):
        self.assertTrue(
            any(
                "named producer" in x
                for x in validate_evidence(bundle(producer=""), 2000, "a" * 40)
            )
        )

    def test_missing_leg(self):
        self.assertTrue(
            any(
                "missing d1 leg" in x
                for x in validate_evidence(
                    bundle(legs={"legacy": {"result": "pass"}}), 2000, "a" * 40
                )
            )
        )

    def test_leg_not_pass(self):
        b = bundle()
        b["legs"]["d1"] = {"result": "fail"}
        self.assertTrue(
            any("d1 leg result" in x for x in validate_evidence(b, 2000, "a" * 40))
        )

    def test_certified_on_stale(self):
        self.assertTrue(
            any(
                "certified on stale" in x
                for x in validate_evidence(bundle(), 200000, "a" * 40)
            )
        )


if __name__ == "__main__":
    unittest.main()
