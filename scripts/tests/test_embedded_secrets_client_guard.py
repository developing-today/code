import sys, unittest

sys.path.insert(0, "scripts")
from embedded_secrets_client_guard import EmbeddedClient, validate


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(
            validate(
                [
                    EmbeddedClient(
                        "bitwarden", "runtime", True, True, True, True, True, True
                    )
                ]
            ),
            [],
        )

    def test_bad_store(self):
        self.assertTrue(
            any(
                "unknown store" in x
                for x in validate(
                    [
                        EmbeddedClient(
                            "vault", "runtime", True, True, True, True, True, True
                        )
                    ]
                )
            )
        )

    def test_no_gating(self):
        self.assertTrue(
            any(
                "gating" in x
                for x in validate(
                    [
                        EmbeddedClient(
                            "bitwarden", "", True, True, True, True, True, True
                        )
                    ]
                )
            )
        )

    def test_no_musl(self):
        self.assertTrue(
            any(
                "musl" in x
                for x in validate(
                    [
                        EmbeddedClient(
                            "bitwarden", "runtime", False, True, True, True, True, True
                        )
                    ]
                )
            )
        )

    def test_no_size(self):
        self.assertTrue(
            any(
                "size" in x
                for x in validate(
                    [
                        EmbeddedClient(
                            "bitwarden", "runtime", True, False, True, True, True, True
                        )
                    ]
                )
            )
        )

    def test_no_classes(self):
        self.assertTrue(
            any(
                "node classes" in x
                for x in validate(
                    [
                        EmbeddedClient(
                            "bitwarden", "runtime", True, True, False, True, True, True
                        )
                    ]
                )
            )
        )

    def test_no_fallback(self):
        self.assertTrue(
            any(
                "fallback" in x
                for x in validate(
                    [
                        EmbeddedClient(
                            "bitwarden", "runtime", True, True, True, False, True, True
                        )
                    ]
                )
            )
        )

    def test_values(self):
        self.assertTrue(
            any(
                "by name" in x
                for x in validate(
                    [
                        EmbeddedClient(
                            "bitwarden", "runtime", True, True, True, True, False, True
                        )
                    ]
                )
            )
        )


if __name__ == "__main__":
    unittest.main()
