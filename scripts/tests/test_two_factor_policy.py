import importlib.util, sys, unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "two_factor_policy.py"
spec = importlib.util.spec_from_file_location("two_factor_policy", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class T(unittest.TestCase):
    def held(self):
        return [
            mod.Factor("sso", "github"),
            mod.Factor("sso", "google"),
            mod.Factor("passkey", "k1"),
            mod.Factor("passkey", "k2"),
        ]

    def policy(self, paths=(("sso", "github"), ("passkey", "k1"))):
        return mod.configure(
            mod.Policy(), self.held(), list(paths), actor="acct", now=1
        )

    def test_default_single_factor(self):
        s = mod.SignIn()
        self.assertEqual(s.satisfy(mod.Policy(), self.held()[0]), "authenticated")

    def test_two_passkeys_allowed(self):
        p = self.policy((("passkey", "k1"), ("passkey", "k2")))
        self.assertTrue(p.enabled)

    def test_two_ssos_allowed(self):
        self.assertTrue(self.policy((("sso", "github"), ("sso", "google"))).enabled)

    def test_same_path_refused(self):
        with self.assertRaises(ValueError):
            self.policy((("sso", "github"), ("sso", "github")))

    def test_unheld_or_inactive_refused(self):
        with self.assertRaises(ValueError):
            self.policy((("sso", "github"), ("passkey", "nope")))

    def test_pending_second_factor_no_tokens(self):
        p = self.policy()
        s = mod.SignIn()
        self.assertEqual(s.satisfy(p, self.held()[0]), "pending-second-factor")
        self.assertFalse(mod.tokens_may_issue(p, s))
        self.assertEqual(s.satisfy(p, self.held()[2]), "authenticated")
        self.assertTrue(mod.tokens_may_issue(p, s))

    def test_same_factor_cannot_satisfy_both(self):
        p = self.policy()
        s = mod.SignIn()
        s.satisfy(p, self.held()[0])
        with self.assertRaises(ValueError):
            s.satisfy(p, self.held()[0])

    def test_disable_audited(self):
        p = self.policy()
        mod.disable(p, actor="acct", now=2)
        self.assertFalse(p.enabled)
        self.assertEqual([a["change"] for a in p.audit], ["enable", "disable"])


if __name__ == "__main__":
    unittest.main()
