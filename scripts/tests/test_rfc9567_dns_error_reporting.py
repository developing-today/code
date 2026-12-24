import importlib.util
import pathlib
import sys
import unittest

_PATH = pathlib.Path(__file__).resolve().parents[1] / "rfc9567_dns_error_reporting.py"
_spec = importlib.util.spec_from_file_location("rfc9567_dns_error_reporting", _PATH)
mod = importlib.util.module_from_spec(_spec)
sys.modules[_spec.name] = mod
_spec.loader.exec_module(mod)


class BuildParseTests(unittest.TestCase):
    def test_round_trip(self):
        report = mod.build_report_query("www.example.com", 6, "agent.example.net")
        self.assertEqual(
            report.qname, "_er.www.example.com.6._er.agent.example.net."
        )
        parsed = mod.parse_report_query(report.qname)
        self.assertEqual(parsed, report)
        self.assertEqual(parsed.ede_code, 6)

    def test_empty_agent_domain_is_opt_out(self):
        for agent in (None, "", ".", "  "):
            self.assertIsNone(mod.build_report_query("www.example.com", 6, agent))
            self.assertFalse(mod.should_report("www.example.com", agent))

    def test_single_ede_option_enforced(self):
        for bad in (
            "_er.www.example.com._er.agent.example",        # no code label
            "_er.www.example.com.six._er.agent.example",   # non-decimal code
            "_er.www.example.com.06._er.agent.example",    # leading zero
            "_er.www.example.com.70000._er.agent.example", # out of range
            "www.example.com.6._er.agent.example",         # no leading _er
            "_er.6._er.agent.example",                     # empty original
            "_er.www.example.com.6._er.",                  # empty agent
        ):
            with self.assertRaises(mod.ErrorReportingError, msg=bad):
                mod.parse_report_query(bad)
        with self.assertRaises(mod.ErrorReportingError):
            mod.build_report_query("www.example.com", 70000, "agent.example")
        with self.assertRaises(mod.ErrorReportingError):
            mod.build_report_query("www.example.com", True, "agent.example")

    def test_loop_guard_never_reports_a_report(self):
        report = mod.build_report_query("www.example.com", 6, "agent.example.net")
        self.assertTrue(mod.is_report_query(report.qname))
        self.assertIsNone(
            mod.build_report_query(report.qname, 6, "agent.example.net")
        )
        self.assertFalse(mod.should_report(report.qname, "agent.example.net"))
        # Depth cap is explicit and one.
        self.assertEqual(mod.MAX_REPORT_DEPTH, 1)
        self.assertIsNone(
            mod.build_report_query("www.example.com", 6, "agent.example", depth=1)
        )

    def test_overlong_constructed_name_suppressed_not_truncated(self):
        long_name = ".".join(["a" * 63] * 3 + ["b" * 40]) + ".example.com"
        self.assertIsNone(
            mod.build_report_query(long_name, 6, "agent.example.net")
        )

    def test_agent_domain_with_er_label_still_parses(self):
        report = mod.build_report_query("example.com", 22, "_er.agent.example")
        parsed = mod.parse_report_query(report.qname)
        self.assertEqual(parsed.agent_domain, "_er.agent.example.")
        self.assertEqual(parsed.ede_code, 22)


if __name__ == "__main__":
    unittest.main()
