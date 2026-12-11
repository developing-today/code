#!/usr/bin/env python3
"""Guard the dated #12518 Cloudflare direct-mode away-check receipt.

Oracle: the recorded service state and Worker health readbacks in the
receipt. This test is offline and does not access the host or Worker.
"""

from pathlib import Path
import unittest


DOC = Path("doc/2026-12-10_12518_direct-away-check.md")


class DirectAwayCheckTests(unittest.TestCase):
    def test_receipt_records_the_stopped_interval_and_edge_state(self):
        text = " ".join(DOC.read_text().split())
        for value in (
            "2026-12-10 16:21:48",
            "2026-12-10 16:22:01 | inactive | inactive | 16:21:37Z | on; primary",
            "2026-12-10 16:23:46 | inactive | inactive | 16:21:37Z | on; primary",
            "2026-12-10 16:26:04 | inactive | inactive | 16:21:37Z | on; primary",
            "2026-12-10 16:27:10 | inactive before restart | inactive before restart | 16:21:37Z | on; primary",
            "2026-12-10 16:27:15 | active | active | 16:27:12Z | on; primary",
            "successful self-checks for board, PRs, priorities, asks, census, done, agents, pipeline, and question sets",
            "5m09s",
            "passed 301 tests across `edge.test.ts`, `direct.test.ts`, and",
            "a device's repeated `ask.reply` with the same action ID posts one",
        ):
            self.assertIn(value, text)

    def test_receipt_does_not_claim_unobserved_ui_or_reply_behavior(self):
        text = " ".join(DOC.read_text().lower().split())
        self.assertIn("no authenticated console browser was available", text)
        self.assertIn("no prompt reply was sent", text)
        self.assertIn("does not establish that the signed-in app displayed fresh", text)
        self.assertIn("#12518 remains open", text)


if __name__ == "__main__":
    unittest.main()
