import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from free_provider_wiring_guard import check_free_wiring

P = [
    {
        "name": "free1",
        "free_models": ["m"],
        "credential_ref": "free1.key",
        "quota_scope": "per-model",
    },
    {"name": "paid1", "free_models": [], "credential_ref": "paid1.key"},
]


class T(unittest.TestCase):
    def test_clean(self):
        self.assertEqual(
            check_free_wiring(
                P,
                [
                    {
                        "name": "c",
                        "legs": [
                            {"provider": "free1", "free": True},
                            {"provider": "paid1", "free": False},
                        ],
                    }
                ],
            ),
            [],
        )

    def test_disabled_with_free(self):
        self.assertIn(
            "disabled-with-free-models:free1",
            check_free_wiring([dict(P[0], disabled=True)], []),
        )

    def test_paid_before_free(self):
        f = check_free_wiring(
            P,
            [
                {
                    "name": "c",
                    "legs": [
                        {"provider": "paid1", "free": False},
                        {"provider": "free1", "free": True},
                    ],
                }
            ],
        )
        self.assertIn("paid-before-free:c:free1", f)

    def test_credential_by_value(self):
        self.assertIn(
            "credential-by-value:free1",
            check_free_wiring([dict(P[0], credential_value="v")], []),
        )

    def test_missing_ref_and_scope(self):
        f = check_free_wiring([{"name": "x", "free_models": ["m"]}], [])
        self.assertIn("missing-credential-ref:x", f)
        self.assertIn("quota-scope-unrecorded:x", f)

    def test_sensitive_to_logging(self):
        p = [dict(P[0], logs_prompts=True)]
        f = check_free_wiring(
            p,
            [
                {
                    "name": "c",
                    "legs": [{"provider": "free1", "free": True, "sensitive_ok": True}],
                }
            ],
        )
        self.assertIn("sensitive-to-logging-free-route:c:free1", f)

    def test_expiring_no_rotation(self):
        self.assertIn(
            "expiring-key-no-rotation:free1",
            check_free_wiring([dict(P[0], key_expires="2026-12-16")], []),
        )

    def test_rotation_ok(self):
        self.assertEqual(
            check_free_wiring(
                [dict(P[0], key_expires="2026-12-16", rotation_plan="rotate")], []
            ),
            [],
        )


if __name__ == "__main__":
    unittest.main()
