#!/usr/bin/env python3
"""Contract checks for the secrets-broker supervisor guard in init-ensure.

Oracle: a live broker is restartable only with positive, explicit health
showing it is neither serving nor refreshing; UNKNOWN health is inert. The
socket-removal statement must be dominated by verified process exit, and a
failed bounded exit must suppress respawn.
"""

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts" / "muse" / "init-ensure.sh"


class SecretsBrokerSafetyTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.source = SCRIPT.read_text()
        start = cls.source.index("# --- Sandbox-local secrets broker")
        end = cls.source.index("# --- gh credential-cache daemon", start)
        cls.block = cls.source[start:end]

    def test_health_is_unknown_until_explicitly_read(self):
        self.assertIn("SB_HEALTH_KNOWN=0", self.block)
        self.assertIn("SB_HEALTH_KNOWN=1", self.block)
        self.assertIn('"refreshing":false', self.block)
        self.assertIn('"refreshing":true', self.block)
        self.assertIn("SB_HEALTH_KNOWN\" = 1", self.block)

    def test_both_health_legs_are_checked(self):
        self.assertIn("for SB_HEALTH_URL in uds tcp", self.block)
        self.assertIn("--unix-socket", self.block)
        self.assertIn("http://127.0.0.1:4800/health", self.block)

    def test_socket_removal_follows_exit_verification(self):
        remove = self.block.index('rm -f "$SB_SOCK"')
        verified = self.block.index('[ "$SB_EXITED" = 1 ]', self.block.index("SB_EXITED=0"))
        self.assertLess(verified, remove)
        self.assertIn('[[ "$SB_STATE" == Z* ]]', self.block)
        self.assertIn('kill -9 "$SB_PID"', self.block)

    def test_live_process_after_bounded_wait_suppresses_respawn(self):
        self.assertIn("SB_RESTART_BLOCKED=1", self.block)
        self.assertRegex(
            self.block,
            re.compile(r'if \[ "\$SB_RESTART_BLOCKED" = 0 \].*?then', re.S),
        )


if __name__ == "__main__":
    unittest.main()
