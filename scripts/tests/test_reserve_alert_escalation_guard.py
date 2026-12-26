import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from reserve_alert_escalation_guard import ReserveAlert, validate


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([ReserveAlert("final-reserve")]), [])

    def test_slow_alert(self):
        self.assertTrue(
            validate([ReserveAlert("final-reserve", alert_delay_minutes=90)])
        )

    def test_unacked(self):
        self.assertTrue(validate([ReserveAlert("final-reserve", acknowledged=False)]))

    def test_slow_escalation(self):
        self.assertTrue(
            validate(
                [
                    ReserveAlert(
                        "final-reserve",
                        acknowledged=False,
                        escalated=True,
                        escalation_delay_minutes=120,
                    )
                ]
            )
        )

    def test_consumed_first(self):
        self.assertTrue(
            validate(
                [ReserveAlert("final-reserve", reserve_consumed_before_alert=True)]
            )
        )

    def test_false_healthy(self):
        self.assertTrue(
            validate([ReserveAlert("final-reserve", reported_healthy=True)])
        )

    def test_negative(self):
        self.assertTrue(
            validate([ReserveAlert("final-reserve", alert_delay_minutes=-1)])
        )

    def test_no_cross_no_alert_needed(self):
        self.assertEqual(
            validate(
                [
                    ReserveAlert(
                        "final-reserve",
                        threshold_crossed=False,
                        alert_delay_minutes=999,
                        acknowledged=False,
                    )
                ]
            ),
            [],
        )


if __name__ == "__main__":
    unittest.main()
