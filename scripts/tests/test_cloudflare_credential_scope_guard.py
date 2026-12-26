import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import cloudflare_credential_scope_guard as guard


class CloudflareCredentialScopeGuardTest(unittest.TestCase):
    def plan(self):
        return copy.deepcopy(guard.GOOD_PLAN)

    def test_good_plan_clean(self):
        self.assertEqual(guard.evaluate(self.plan()), [])

    def test_admin_token_in_worker_secrets_or_env(self):
        p = self.plan()
        p["admin_token_in_worker_secrets_or_env"] = True
        self.assertTrue(guard.evaluate(p))

    def test_day_to_day_token_scoped(self):
        p = self.plan()
        p["day_to_day_token_scoped"] = False
        self.assertTrue(guard.evaluate(p))

    def test_r2_token_bucket_scoped(self):
        p = self.plan()
        p["r2_token_bucket_scoped"] = False
        self.assertTrue(guard.evaluate(p))

    def test_inference_token_inference_only(self):
        p = self.plan()
        p["inference_token_inference_only"] = False
        self.assertTrue(guard.evaluate(p))

    def test_single_broad_key_in_use(self):
        p = self.plan()
        p["single_broad_key_in_use"] = True
        self.assertTrue(guard.evaluate(p))

    def test_tokens_live_tested_at_mint(self):
        p = self.plan()
        p["tokens_live_tested_at_mint"] = False
        self.assertTrue(guard.evaluate(p))

    def test_ondisk_secrets_backed_up_bitwarden(self):
        p = self.plan()
        p["ondisk_secrets_backed_up_bitwarden"] = False
        self.assertTrue(guard.evaluate(p))


if __name__ == "__main__":
    unittest.main()
