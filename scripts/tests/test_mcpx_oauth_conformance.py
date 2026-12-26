"""mcpx OAuth conformance accounting tests (#1950)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "mcpx_oauth_conformance.py"
spec = importlib.util.spec_from_file_location("mcpx_oauth_conformance", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


def rows(pending=0, waived=0, waive_reason="n/a for stdio"):
    out = []
    for i in range(61):
        status, reason = "pass", None
        if i < pending:
            status = "pending"
        elif i < pending + waived:
            status, reason = "waived", waive_reason
        out.append(
            mod.Row(
                f"auth/{i:02d}",
                "client" if i % 2 else "server",
                "2025-03-26",
                status,
                reason,
            )
        )
    return out


class OauthConformanceTest(unittest.TestCase):
    def test_complete_when_all_pass_or_waived_with_decision_and_gate(self):
        got = mod.audit(
            rows(waived=3), decision_recorded=True, mcp_rejects_unauthenticated=True
        )
        self.assertTrue(got.complete)
        self.assertEqual(got.counts["pass"], 58)

    def test_pending_rows_block_completion_and_are_listed(self):
        got = mod.audit(
            rows(pending=2), decision_recorded=True, mcp_rejects_unauthenticated=True
        )
        self.assertFalse(got.complete)
        self.assertEqual(len(got.pending), 2)

    def test_waiver_without_reason_invalid(self):
        got = mod.audit(
            rows(waived=1, waive_reason="  "),
            decision_recorded=True,
            mcp_rejects_unauthenticated=True,
        )
        self.assertFalse(got.ok)

    def test_dropped_row_is_error(self):
        got = mod.audit(
            rows()[:-1], decision_recorded=True, mcp_rejects_unauthenticated=True
        )
        self.assertFalse(got.ok)

    def test_missing_decision_blocks(self):
        got = mod.audit(
            rows(), decision_recorded=False, mcp_rejects_unauthenticated=True
        )
        self.assertFalse(got.complete)

    def test_open_mcp_gate_blocks(self):
        got = mod.audit(
            rows(), decision_recorded=True, mcp_rejects_unauthenticated=False
        )
        self.assertFalse(got.complete)

    def test_duplicate_row_flagged(self):
        dup = rows()
        dup[1] = dup[0]
        got = mod.audit(dup, decision_recorded=True, mcp_rejects_unauthenticated=True)
        self.assertFalse(got.ok)


if __name__ == "__main__":
    unittest.main()
