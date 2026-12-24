import sys, unittest, pathlib

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "scripts"))
import ci_tiering_guard as m


class T(unittest.TestCase):
    def test_self(self):
        m.self_check()

    def test_good(self):
        self.assertEqual(m.audit(m.good()) == [], True)

    def test_empty(self):
        self.assertEqual(m.audit({}) == [], False)

    def test_missing_soak(self):
        self.assertEqual(
            m.audit(
                {
                    **m.good(),
                    "tiers": {
                        k: v for k, v in m.good()["tiers"].items() if k != "soak"
                    },
                }
            )
            == [],
            False,
        )

    def test_budget_order(self):
        self.assertEqual(
            m.audit(
                dict(
                    m.good(),
                    tiers={
                        **m.good()["tiers"],
                        "smoke": {**m.good()["tiers"]["smoke"], "time_budget_s": 99999},
                    },
                )
            )
            == [],
            False,
        )

    def test_no_guards(self):
        self.assertEqual(
            m.audit(
                dict(
                    m.good(),
                    tiers={
                        **m.good()["tiers"],
                        "soak": {**m.good()["tiers"]["soak"], "environment_guards": []},
                    },
                )
            )
            == [],
            False,
        )

    def test_no_shared(self):
        self.assertEqual(m.audit({**m.good(), "shared_machinery": False}) == [], False)

    def test_silent_fork(self):
        self.assertEqual(
            m.audit({**m.good(), "forks_parent_decision": True}) == [], False
        )

    def test_recorded_fork(self):
        self.assertEqual(
            m.audit({**m.good(), "forks_parent_decision": True, "fork_recorded": True})
            == [],
            True,
        )


if __name__ == "__main__":
    unittest.main()
