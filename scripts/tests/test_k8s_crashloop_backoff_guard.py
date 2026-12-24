import sys, os, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from k8s_crashloop_backoff_guard import audit

good = {
    "max_container_restart_period_s": 60,
    "initial_backoff_s": 10,
    "fast_recovery_label_selector": "recovery=fast",
    "restart_rate_alert_per_min": 20,
    "restart_policy": "Always",
}


class T(unittest.TestCase):
    def test_1(self):
        assert audit(good) == []

    def test_2(self):
        assert any(
            "storm" in x for x in audit({**good, "max_container_restart_period_s": 5})
        )

    def test_3(self):
        assert any(
            "unbounded" in x
            for x in audit({**good, "max_container_restart_period_s": 7200})
        )

    def test_4(self):
        assert any(
            "initial backoff" in x
            for x in audit(
                {**good, "max_container_restart_period_s": 30, "initial_backoff_s": 60}
            )
        )

    def test_5(self):
        assert any(
            "label selector" in x
            for x in audit(
                {k: v for k, v in good.items() if k != "fast_recovery_label_selector"}
            )
        )

    def test_6(self):
        assert any(
            "alert" in x
            for x in audit(
                {k: v for k, v in good.items() if k != "restart_rate_alert_per_min"}
            )
        )

    def test_7(self):
        assert any(
            "Never" in x
            for x in audit(
                {**good, "restart_policy": "Never", "expects_crashloop_recovery": True}
            )
        )

    def test_8(self):
        assert any("default 300" in x for x in audit({}))


if __name__ == "__main__":
    unittest.main()
