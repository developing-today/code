"""Repo-shipped schedule contract for class-A/R2 restore verification."""

import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[3]
SYSTEMD = ROOT / "infra" / "turso-mesh-backup" / "systemd"
SERVICE_NAME = "turso-mesh-restore-verify-class-a-r2"
SERVICE = SYSTEMD / f"{SERVICE_NAME}.service"
TIMER = SYSTEMD / f"{SERVICE_NAME}.timer"
REGISTRY = ROOT / "doc" / "fleet-schedule-registry.md"


class ClassAR2RestoreScheduleTests(unittest.TestCase):
    def test_service_uses_repository_receipt_and_password_variable_name(self):
        self.assertTrue(SERVICE.is_file(), "class-A/R2 restore service is missing")
        service = SERVICE.read_text(encoding="utf-8")

        self.assertIn("Type=oneshot", service)
        self.assertIn("UMask=0077", service)
        self.assertIn(
            "EnvironmentFile=%h/.config/turso-mesh-backup/environment", service
        )
        self.assertIn("--store r2", service)
        self.assertIn("--repo ${TURSO_MESH_RESTIC_REPOSITORY}", service)
        self.assertIn("--record-dir %h/backups/mesh/restore-verification", service)
        self.assertIn("--scratch-parent %t/turso-mesh-restore-verify", service)
        self.assertIn("--password-env ${TURSO_MESH_RESTIC_PASSWORD_ENV}", service)
        self.assertIn("turso-mesh-restore-verify.py run", service)

    def test_timer_is_weekly_persistent_and_activates_the_service(self):
        self.assertTrue(TIMER.is_file(), "class-A/R2 restore timer is missing")
        timer = TIMER.read_text(encoding="utf-8")

        self.assertIn("OnCalendar=Tue *-*-* 08:10:00", timer)
        self.assertIn("Persistent=true", timer)
        self.assertIn("RandomizedDelaySec=30m", timer)
        self.assertIn(f"Unit={SERVICE_NAME}.service", timer)

    def test_registry_records_the_uninstalled_repo_schedule(self):
        registry = REGISTRY.read_text(encoding="utf-8")

        self.assertIn(f"`{SERVICE_NAME}.timer`", registry)
        self.assertIn("repo-shipped, not yet installed", registry)
        self.assertIn("OnCalendar=Tue *-*-* 08:10:00", registry)
        self.assertIn(f"{SERVICE_NAME}.service", registry)
        self.assertIn("mesh class A — R2", registry)


class ClassALaptopRestoreScheduleTests(unittest.TestCase):
    """Oracle: the repo-shipped unit, timer and registry agree on the laptop pair."""

    service_name = "turso-mesh-restore-verify-class-a-laptop"
    service = SYSTEMD / f"{service_name}.service"
    timer = SYSTEMD / f"{service_name}.timer"

    def test_service_uses_laptop_repository_shared_receipt_path_and_password_name(self):
        self.assertTrue(
            self.service.is_file(), "class-A/laptop restore service is missing"
        )
        service = self.service.read_text(encoding="utf-8")

        self.assertIn("Type=oneshot", service)
        self.assertIn("UMask=0077", service)
        self.assertIn(
            "EnvironmentFile=%h/.config/turso-mesh-backup/environment", service
        )
        self.assertIn("--store laptop", service)
        self.assertIn("--repo ${TURSO_MESH_LAPTOP_REPOSITORY}", service)
        self.assertIn("--record-dir %h/backups/mesh/restore-verification", service)
        self.assertIn("--scratch-parent %t/turso-mesh-restore-verify", service)
        self.assertIn("--password-env ${TURSO_MESH_RESTIC_PASSWORD_ENV}", service)
        self.assertIn("turso-mesh-restore-verify.py run", service)

    def test_timer_is_weekly_wednesday_after_the_r2_pair(self):
        self.assertTrue(self.timer.is_file(), "class-A/laptop restore timer is missing")
        timer = self.timer.read_text(encoding="utf-8")

        self.assertIn("OnCalendar=Wed *-*-* 08:10:00", timer)
        self.assertIn("Persistent=true", timer)
        self.assertIn("RandomizedDelaySec=30m", timer)
        self.assertIn(f"Unit={self.service_name}.service", timer)

    def test_registry_records_the_uninstalled_laptop_schedule(self):
        registry = REGISTRY.read_text(encoding="utf-8")

        self.assertIn(f"`{self.service_name}.timer`", registry)
        self.assertIn("repo-shipped, not yet installed", registry)
        self.assertIn("OnCalendar=Wed *-*-* 08:10:00", registry)
        self.assertIn(f"{self.service_name}.service", registry)
        self.assertIn("mesh class A — laptop", registry)
        self.assertIn("class-a.laptop.json", registry)


class ClassADriveRestoreScheduleTests(unittest.TestCase):
    """Oracle: the repo-shipped unit, timer and registry agree on the Drive pair."""

    service_name = "turso-mesh-restore-verify-class-a-drive"
    service = SYSTEMD / f"{service_name}.service"
    timer = SYSTEMD / f"{service_name}.timer"

    def test_service_uses_drive_repository_shared_receipt_path_and_password_name(self):
        self.assertTrue(
            self.service.is_file(), "class-A/Drive restore service is missing"
        )
        service = self.service.read_text(encoding="utf-8")

        self.assertIn("Type=oneshot", service)
        self.assertIn("UMask=0077", service)
        self.assertIn(
            "EnvironmentFile=%h/.config/turso-mesh-backup/environment", service
        )
        self.assertIn("--store drive", service)
        self.assertIn("--repo ${TURSO_MESH_DRIVE_REPOSITORY}", service)
        self.assertIn("--record-dir %h/backups/mesh/restore-verification", service)
        self.assertIn("--scratch-parent %t/turso-mesh-restore-verify", service)
        self.assertIn("--password-env ${TURSO_MESH_RESTIC_PASSWORD_ENV}", service)
        self.assertIn("turso-mesh-restore-verify.py run", service)

    def test_timer_is_weekly_thursday_after_the_laptop_pair(self):
        self.assertTrue(self.timer.is_file(), "class-A/Drive restore timer is missing")
        timer = self.timer.read_text(encoding="utf-8")

        self.assertIn("OnCalendar=Thu *-*-* 08:10:00", timer)
        self.assertIn("Persistent=true", timer)
        self.assertIn("RandomizedDelaySec=30m", timer)
        self.assertIn(f"Unit={self.service_name}.service", timer)

    def test_registry_records_the_uninstalled_drive_schedule(self):
        registry = REGISTRY.read_text(encoding="utf-8")

        self.assertIn(f"`{self.service_name}.timer`", registry)
        self.assertIn("repo-shipped, not yet installed", registry)
        self.assertIn("OnCalendar=Thu *-*-* 08:10:00", registry)
        self.assertIn(f"{self.service_name}.service", registry)
        self.assertIn("mesh class A — Drive", registry)
        self.assertIn("class-a.drive.json", registry)


if __name__ == "__main__":
    unittest.main()
