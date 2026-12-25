import sys, unittest

sys.path.insert(0, "scripts")
import audit_ledger_seal_guard as g


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(g.validate(g.GOOD), [])

    def test_empty(self):
        self.assertEqual(g.validate({"entries": []}), ["no-entries-recorded"])

    def test_gap(self):
        self.assertEqual(
            g.validate(
                {
                    "entries": [
                        {"seq": 1, "digest": "d", "verdict": "complete"},
                        {
                            "seq": 3,
                            "digest": "e",
                            "prev_digest": "d",
                            "verdict": "complete",
                        },
                    ]
                }
            ),
            ["seq-gap"],
        )

    def test_dup(self):
        self.assertEqual(
            g.validate(
                {
                    "entries": [
                        {"seq": 1, "digest": "d", "verdict": "complete"},
                        {
                            "seq": 1,
                            "digest": "e",
                            "prev_digest": "d",
                            "verdict": "complete",
                        },
                    ]
                }
            ),
            ["duplicate-seq", "seq-gap"],
        )

    def test_no_digest(self):
        self.assertEqual(
            g.validate({"entries": [{"seq": 1, "verdict": "complete"}]}),
            ["entry-digest-missing"],
        )

    def test_bad_verdict(self):
        self.assertEqual(
            g.validate({"entries": [{"seq": 1, "digest": "d", "verdict": "maybe"}]}),
            ["verdict-unknown"],
        )

    def test_seal_no_digest(self):
        self.assertEqual(
            g.validate(
                {
                    "entries": [{"seq": 1, "digest": "d", "verdict": "complete"}],
                    "sealed": True,
                }
            ),
            ["sealed-without-digest"],
        )

    def test_ceiling(self):
        self.assertEqual(
            g.validate(
                {
                    "entries": [{"seq": 1, "digest": "d", "verdict": "complete"}],
                    "ceiling_reached": True,
                }
            ),
            ["ceiling-without-continuation"],
        )


if __name__ == "__main__":
    unittest.main()
