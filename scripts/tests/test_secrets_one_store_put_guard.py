import sys, unittest

sys.path.insert(0, "scripts")
from secrets_one_store_put_guard import SecretsOneStorePutGuardSlice, validate, _sound


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([_sound()]), [])

    def test_missing_one_store_node_ok(self):
        self.assertTrue(
            any(
                "Bitwarden-only node can put wi" in x
                for x in validate(
                    [
                        SecretsOneStorePutGuardSlice(
                            "x",
                            one_store_node_ok=False,
                            authenticated_policy_gated=True,
                            value_never_argv_logs=True,
                            bitwarden_first=True,
                            mirror_failure_named=True,
                            unauth_refused_first=True,
                            no_put_exposure=True,
                            both_stores_stamped=True,
                        )
                    ]
                )
            )
        )

    def test_missing_authenticated_policy_gated(self):
        self.assertTrue(
            any(
                "put travels an authenticated, " in x
                for x in validate(
                    [
                        SecretsOneStorePutGuardSlice(
                            "x",
                            one_store_node_ok=True,
                            authenticated_policy_gated=False,
                            value_never_argv_logs=True,
                            bitwarden_first=True,
                            mirror_failure_named=True,
                            unauth_refused_first=True,
                            no_put_exposure=True,
                            both_stores_stamped=True,
                        )
                    ]
                )
            )
        )

    def test_missing_value_never_argv_logs(self):
        self.assertTrue(
            any(
                "secret value travels on stdin " in x
                for x in validate(
                    [
                        SecretsOneStorePutGuardSlice(
                            "x",
                            one_store_node_ok=True,
                            authenticated_policy_gated=True,
                            value_never_argv_logs=False,
                            bitwarden_first=True,
                            mirror_failure_named=True,
                            unauth_refused_first=True,
                            no_put_exposure=True,
                            both_stores_stamped=True,
                        )
                    ]
                )
            )
        )

    def test_missing_bitwarden_first(self):
        self.assertTrue(
            any(
                "laptop broker commits to Bitwa" in x
                for x in validate(
                    [
                        SecretsOneStorePutGuardSlice(
                            "x",
                            one_store_node_ok=True,
                            authenticated_policy_gated=True,
                            value_never_argv_logs=True,
                            bitwarden_first=False,
                            mirror_failure_named=True,
                            unauth_refused_first=True,
                            no_put_exposure=True,
                            both_stores_stamped=True,
                        )
                    ]
                )
            )
        )

    def test_missing_mirror_failure_named(self):
        self.assertTrue(
            any(
                "mirror failure reports committ" in x
                for x in validate(
                    [
                        SecretsOneStorePutGuardSlice(
                            "x",
                            one_store_node_ok=True,
                            authenticated_policy_gated=True,
                            value_never_argv_logs=True,
                            bitwarden_first=True,
                            mirror_failure_named=False,
                            unauth_refused_first=True,
                            no_put_exposure=True,
                            both_stores_stamped=True,
                        )
                    ]
                )
            )
        )

    def test_missing_unauth_refused_first(self):
        self.assertTrue(
            any(
                "unauthenticated callers refuse" in x
                for x in validate(
                    [
                        SecretsOneStorePutGuardSlice(
                            "x",
                            one_store_node_ok=True,
                            authenticated_policy_gated=True,
                            value_never_argv_logs=True,
                            bitwarden_first=True,
                            mirror_failure_named=True,
                            unauth_refused_first=False,
                            no_put_exposure=True,
                            both_stores_stamped=True,
                        )
                    ]
                )
            )
        )

    def test_duplicate(self):
        self.assertTrue(validate([_sound(), _sound()]))


if __name__ == "__main__":
    unittest.main()
