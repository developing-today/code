#!/usr/bin/env python3
"""The backup docs describe the current live D1 queue and its backup.

Oracle: README, runbook, and schedule registry name D1 `fleet-queue` as
the live source, D1 `fleet-queue-backup` as its backup, and the deleted
Turso `fleet-queue` database as unavailable for rollback. The historical
Turso runbook must identify its old instructions as superseded.

Run: python3 -I tests/test_database_name_contract.py
"""

from pathlib import Path
import unittest


ROOT = Path(__file__).resolve().parents[3]


def _normalized(path):
    return " ".join(path.read_text(encoding="utf-8").split())


class DatabaseNameContractTests(unittest.TestCase):
    def test_readme_names_live_plane_and_backup_copy_separately(self):
        readme = _normalized(ROOT / "infra" / "fleet-queue-backup" / "README.md")
        self.assertTrue("live queue database is D1 `fleet-queue`" in readme)
        self.assertTrue("c17186b0-e27f-4b0b-9429-54c1ecf2f4fb" in readme)
        self.assertTrue(
            "d1-gateway.developing-today.workers.dev/db/fleet-queue" in readme
        )
        self.assertTrue("former live Turso `fleet-queue`" in readme)
        self.assertTrue("separate backup D1 database is `fleet-queue-backup`" in readme)
        self.assertTrue("was deleted on 2026-12-24" in readme)
        self.assertFalse("retained only for the documented rollback window" in readme)
        self.assertFalse("only for an intentional rollback" in readme)

    def test_runbook_names_the_live_d1_source_and_active_export(self):
        runbook = _normalized(
            ROOT / "infra" / "fleet-queue-backup" / "docs" / "RUNBOOK.md"
        )
        self.assertTrue("Live queue database:** D1 `fleet-queue`" in runbook)
        self.assertTrue("Backup D1 database:** D1 `fleet-queue-backup`" in runbook)
        self.assertTrue("fleet-queue-backup-export-d1.service" in runbook)
        self.assertTrue("fleet-queue-backup-export-d1.timer" in runbook)
        self.assertTrue("former live Turso `fleet-queue` database" in runbook)
        self.assertTrue("was deleted on 2026-12-24" in runbook)
        self.assertTrue("restore into a fresh D1" in runbook)
        self.assertFalse(
            "Rollback is conditional on the queue itself being deliberately returned"
            in runbook
        )

    def test_schedule_registry_labels_export_source_and_backup_database(self):
        registry = _normalized(ROOT / "doc" / "fleet-schedule-registry.md")
        self.assertTrue("former source: Turso `fleet-queue`" in registry)
        self.assertTrue("D1 `fleet-queue` → backup D1 `fleet-queue-backup`" in registry)
        self.assertTrue("backup D1 `fleet-queue-backup`" in registry)
        self.assertTrue("D1 `fleet-queue` is the live source" in registry)
        self.assertTrue(
            "former Turso `fleet-queue` database was deleted on 2026-12-24" in registry
        )
        self.assertFalse("live-source authority is unresolved" in registry)

    def test_historical_turso_runbook_discloses_current_d1_state(self):
        cutover = _normalized(ROOT / "doc" / "fleet" / "queue-turso-cutover.md")
        self.assertTrue("historical Turso cutover record" in cutover)
        self.assertTrue("The live queue source is now D1 `fleet-queue`" in cutover)
        self.assertTrue(
            "former live Turso `fleet-queue` database was deleted on 2026-12-24"
            in cutover
        )


if __name__ == "__main__":
    unittest.main()
