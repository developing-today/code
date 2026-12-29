import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from otel_span_status_audit import audit_helper, audit_helpers, scan_source  # noqa: E402


class TestAuditHelper(unittest.TestCase):
    def test_clean_rpc_helper(self):
        self.assertEqual(
            audit_helper(
                {
                    "name": "rpc",
                    "sets_ok_on_success": False,
                    "records_exception": True,
                    "sets_error_on_exception": True,
                    "consumer_kind": "rpc",
                    "propagation": "parent",
                }
            ),
            [],
        )

    def test_library_ok_flagged(self):
        f = audit_helper({"name": "h", "sets_ok_on_success": True})
        self.assertTrue(any("Unset" in x for x in f), f)

    def test_exception_without_error_flagged(self):
        f = audit_helper(
            {"name": "h", "records_exception": True, "sets_error_on_exception": False}
        )
        self.assertTrue(any("Status=Error" in x for x in f), f)

    def test_batch_parent_flagged_link_clean(self):
        f = audit_helper(
            {"name": "b", "consumer_kind": "batch", "propagation": "parent"}
        )
        self.assertTrue(any("Span Links" in x for x in f), f)
        self.assertEqual(
            audit_helper(
                {"name": "b", "consumer_kind": "queue", "propagation": "link"}
            ),
            [],
        )

    def test_inventory_scope_recorded(self):
        r = audit_helpers([{"name": "a"}, {"name": "b", "sets_ok_on_success": True}])
        self.assertEqual(r["checked"], ["a", "b"])
        self.assertFalse(r["clean"])


class TestScanSource(unittest.TestCase):
    def test_ok_in_library_flagged(self):
        self.assertTrue(scan_source("span.set_status(StatusCode.OK)"))
        self.assertEqual(
            scan_source("span.set_status(StatusCode.OK)", is_library=False), []
        )

    def test_exception_pairing(self):
        self.assertTrue(scan_source("span.record_exception(e)"))
        self.assertEqual(
            scan_source("span.record_exception(e)\nspan.set_status(StatusCode.ERROR)"),
            [],
        )

    def test_clean_source(self):
        self.assertEqual(
            scan_source("with tracer.start_as_current_span('op'): pass"), []
        )


if __name__ == "__main__":
    unittest.main()
