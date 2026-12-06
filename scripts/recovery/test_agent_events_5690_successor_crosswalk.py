#!/usr/bin/env python3
"""Acceptance check for the #5690 successor crosswalk.

Oracle: the checked-in #5690 writer/reader inventories and quota-ledger
producer/consumer code paths must each appear in the crosswalk, while runtime
state remains explicitly unverified. This is a documentation contract check;
it performs no database, network, or deployment access.
"""

from pathlib import Path
import unittest


DOC = Path("doc/fleet/agent-events-5690-successor-consumer-crosswalk.md")
EVENT_IDS = {"W1", "W2", "W3", "W4", "W5", "R1", "R2", "R3", "R4"}
QUOTA_IDS = {"Q1", "Q2", "Q3"}


class SuccessorCrosswalkTests(unittest.TestCase):
    def test_every_inventory_path_has_an_evidence_row(self):
        text = DOC.read_text()
        rows = [line for line in text.splitlines() if line.startswith("| ")]
        ids = {line.split("|", 2)[1].strip() for line in rows}
        self.assertTrue(
            EVENT_IDS <= ids, f"event inventory rows missing: {EVENT_IDS - ids}"
        )
        self.assertTrue(
            QUOTA_IDS <= ids, f"quota inventory rows missing: {QUOTA_IDS - ids}"
        )
        for row in rows:
            if row.split("|", 2)[1].strip() in EVENT_IDS | QUOTA_IDS:
                self.assertRegex(row, r"(?:doc/|pkgs/|pm-stack/)[^ |]+")
                self.assertIn("not established", row.lower())

    def test_current_routing_controls_are_distinguished_from_history(self):
        # Oracle: reviewer-verified source contracts, not historical comments.
        text = DOC.read_text()
        for token in (
            "D1 gateway",
            "FLEET_PLATFORM_URL",
            "TURSO_QUOTA_SINK=0",
            "EVENTS_BROKER_URL",
            "compatibility/logging remnant",
            "only supported queue backend",
            "observe_only=true",
        ):
            self.assertIn(token, text)
        self.assertNotIn("Intended read is the Turso quota ledger", text)

    def test_document_preserves_the_evidence_boundary(self):
        text = DOC.read_text().lower()
        self.assertIn("deployment state is not established", text)
        self.assertIn("no production", text)
        self.assertIn("reader flip", text)


if __name__ == "__main__":
    unittest.main()
