import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from fleet_tool_epic_guard import audit, LABEL, REQUIRED_LEGS


def rec(**kw):
    d = {
        "children": [{"number": 8583, "labels": [LABEL], "sub_issue": True}],
        "routes": [
            {
                "name": "queue",
                "through_fleet_door": True,
                "fallback": "mirror",
                "degraded_mode": "ro",
            }
        ],
        "legs": {leg: True for leg in REQUIRED_LEGS},
    }
    d.update(kw)
    return d


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(audit(rec()), [])

    def test_missing_label(self):
        self.assertTrue(
            any(
                "label" in f
                for f in audit(
                    rec(children=[{"number": 1, "labels": [], "sub_issue": True}])
                )
            )
        )

    def test_unlinked(self):
        self.assertTrue(
            any(
                "sub-issue" in f
                for f in audit(rec(children=[{"number": 1, "labels": [LABEL]}]))
            )
        )

    def test_link_exception(self):
        self.assertEqual(
            audit(
                rec(
                    children=[
                        {"number": 1, "labels": [LABEL], "link_exception": "noted"}
                    ]
                )
            ),
            [],
        )

    def test_bypass(self):
        self.assertTrue(
            any(
                "bypasses" in f
                for f in audit(
                    rec(routes=[{"name": "q", "fallback": "m", "degraded_mode": "ro"}])
                )
            )
        )

    def test_no_fallback(self):
        self.assertTrue(
            any(
                "fallback" in f
                for f in audit(
                    rec(
                        routes=[
                            {
                                "name": "q",
                                "through_fleet_door": True,
                                "degraded_mode": "ro",
                            }
                        ]
                    )
                )
            )
        )

    def test_no_degraded(self):
        self.assertTrue(
            any(
                "degraded" in f
                for f in audit(
                    rec(
                        routes=[
                            {"name": "q", "through_fleet_door": True, "fallback": "m"}
                        ]
                    )
                )
            )
        )

    def test_missing_leg_and_new(self):
        f = audit(rec(legs={}, new_issue={}))
        self.assertTrue(any("leg backup" in x for x in f))
        self.assertTrue(any("new issue" in x for x in f))


if __name__ == "__main__":
    unittest.main()
