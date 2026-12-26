import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from egress_budget_guard import evaluate, self_check


def codes(r):
    return {f["code"] for f in evaluate(r)}


def report(**kw):
    counter = {"source": "edge snmp", "survives_reboot": True}
    base = {
        "wan_counters": {"ingress": dict(counter), "egress": dict(counter)},
        "series": [
            {
                "name": "cf-origin",
                "label": "measured",
                "source": "cf analytics",
                "value": 10,
                "allowance": None,
                "allowance_verified": False,
            }
        ],
        "envelope_bytes": 1000,
        "used_bytes": 100,
        "alerts_fired": [],
    }
    base.update(kw)
    return base


class T(unittest.TestCase):
    def test_clean_and_self_check(self):
        self.assertEqual(evaluate(report()), [])
        self.assertTrue(self_check())

    def test_counter_source_and_persistence(self):
        r = report(wan_counters={"ingress": {}, "egress": {}})
        self.assertEqual(
            codes(r), {"egress-counter-source-unnamed", "egress-counter-not-persistent"}
        )

    def test_counter_reset_gap(self):
        c = {"source": "edge", "survives_reboot": True, "reset_seen": True}
        r = report(wan_counters={"ingress": c, "egress": c})
        self.assertEqual(codes(r), {"egress-counter-reset-undocumented"})

    def test_carrier_rate_not_allowance(self):
        self.assertEqual(
            codes(report(carrier_rate_as_allowance=True)),
            {"egress-carrier-rate-as-allowance"},
        )

    def test_series_labelling(self):
        r = report(
            series=[
                {"name": "a", "label": "guessed"},
                {"name": "b", "label": "measured"},
                {"name": "c", "label": "unavailable", "value": 5},
                {
                    "name": "d",
                    "label": "estimated",
                    "allowance": 100,
                    "allowance_verified": False,
                },
            ]
        )
        self.assertEqual(
            codes(r),
            {
                "egress-series-unlabelled",
                "egress-measured-without-source",
                "egress-unavailable-with-value",
                "egress-allowance-unverified",
            },
        )

    def test_warn_alert_at_70(self):
        self.assertEqual(codes(report(used_bytes=750)), {"egress-warn-alert-missing"})
        self.assertEqual(evaluate(report(used_bytes=750, alerts_fired=["70"])), [])

    def test_stop_at_85(self):
        r = report(
            used_bytes=900,
            alerts_fired=["70"],
            optional_bulk_admitted=True,
            critical_traffic_disabled=True,
        )
        self.assertEqual(
            codes(r),
            {
                "egress-stop-alert-missing",
                "egress-bulk-admitted-over-stop",
                "egress-critical-traffic-disabled",
            },
        )


if __name__ == "__main__":
    unittest.main()
