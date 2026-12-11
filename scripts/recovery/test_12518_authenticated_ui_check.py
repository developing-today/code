#!/usr/bin/env python3
"""Guard the dated #12518 authenticated UI capability check.

Oracle: queue task #27975 permits a terminal capability-gap record when
no authenticated browser is available, but forbids claiming that the
signed-in page or a real prompt reply was verified.
Arguments: none.
"""

from pathlib import Path
import unittest


DOC = Path("doc/2026-12-11_12518_authenticated-ui-check.md")


class AuthenticatedUiCheckTests(unittest.TestCase):
    def test_receipt_records_the_exact_missing_browser_capability(self):
        text = " ".join(DOC.read_text().split())
        self.assertIn(
            "At 2026-12-11T04:35:22Z, `cua.getState` returned `apps: []` and `browsers: []`",
            text,
        )
        self.assertIn(
            "No connected Chrome or built-in browser tools were available", text
        )
        self.assertIn(
            "No already-authenticated `pm.security.cab` session was accessible", text
        )

    def test_receipt_does_not_claim_ui_or_prompt_reply_acceptance(self):
        text = " ".join(DOC.read_text().lower().split())
        self.assertIn("no signed-in page was inspected", text)
        self.assertIn("no prompt reply was sent", text)
        self.assertIn(
            "console service and redeploy timer were not stopped or changed", text
        )
        self.assertIn("acceptance remains unverified", text)


if __name__ == "__main__":
    unittest.main()
