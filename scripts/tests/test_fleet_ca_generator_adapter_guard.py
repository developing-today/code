import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from fleet_ca_generator_adapter_guard import evaluate, OK


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_csprng(self):
        self.assertIn(
            "no-csprng-source", evaluate(dict(OK, **{"csprng_source": False}))
        )

    def test_sampling(self):
        self.assertIn(
            "biased-sampling", evaluate(dict(OK, **{"uniform_sampling": False}))
        )

    def test_entropy(self):
        self.assertIn(
            "entropy-floor-unchecked",
            evaluate(dict(OK, **{"entropy_floor_checked": False})),
        )

    def test_secret(self):
        self.assertIn(
            "secret-in-argv-or-log",
            evaluate(dict(OK, **{"secret_in_argv_or_log": True})),
        )

    def test_separation(self):
        self.assertIn(
            "public-private-not-separated",
            evaluate(dict(OK, **{"public_private_separated": False})),
        )

    def test_ssh(self):
        self.assertIn(
            "ssh-rotation-without-rollback",
            evaluate(dict(OK, **{"rollback_and_lockout_guard": False})),
        )

    def test_iroh(self):
        self.assertIn(
            "iroh-presented-as-x509",
            evaluate(dict(OK, **{"iroh_presented_as_x509": True})),
        )


if __name__ == "__main__":
    unittest.main()
