import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from esp32_platform_guard import audit_board, audit_ota, audit_provisioning


class T(unittest.TestCase):
    def test_board_ok(self):
        self.assertEqual(
            audit_board({"reference_board": "s3", "capability_subset": ["mqtt"]}), []
        )

    def test_board_undeclared(self):
        self.assertTrue(audit_board({"capability_subset": ["mqtt"]}))

    def test_frame_budget(self):
        self.assertTrue(
            audit_board(
                {
                    "reference_board": "s3",
                    "capability_subset": ["m"],
                    "frame_budget_bytes": 128 * 1024,
                }
            )
        )

    def test_ram(self):
        self.assertTrue(
            audit_board(
                {
                    "reference_board": "s3",
                    "capability_subset": ["m"],
                    "free_ram_bytes": 1024,
                }
            )
        )

    def test_prov_ok(self):
        self.assertEqual(
            audit_provisioning(
                {"device_generated_key": True, "enrolment_revocation": True}
            ),
            [],
        )

    def test_shared_secret(self):
        self.assertTrue(
            audit_provisioning(
                {
                    "device_generated_key": True,
                    "enrolment_revocation": True,
                    "shared_secret_across_devices": True,
                }
            )
        )

    def test_ota_ok(self):
        self.assertEqual(
            audit_ota(
                {
                    "signed_firmware": True,
                    "rollback_slot": True,
                    "power_loss_safe": True,
                    "wifi_failure_mode": "backoff",
                }
            ),
            [],
        )

    def test_ota_unsigned_no_rollback(self):
        self.assertGreaterEqual(len(audit_ota({})), 3)


if __name__ == "__main__":
    unittest.main()
