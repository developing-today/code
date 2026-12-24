"""Pages custom-domain cutover tests (#1943)."""
import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "pages_custom_domain.py"
spec = importlib.util.spec_from_file_location("pages_custom_domain", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)

Record = mod.Record
TARGET = "dezren39.github.io"


class PagesDomainTest(unittest.TestCase):
    def test_explicit_cname_beats_wildcard_parking(self):
        records = [Record("*.drewrypope.com", "CNAME", "uixie.porkbun.com"),
                   Record("mcpx.drewrypope.com", "CNAME", TARGET)]
        result = mod.assess("mcpx.drewrypope.com", records, TARGET,
                            ["drewrypope.com"], cert_ready=True,
                            enforce_https=True)
        self.assertTrue(result["ready"], result)

    def test_wildcard_parking_needs_explicit_cname(self):
        records = [Record("*.drewrypope.com", "CNAME", "uixie.porkbun.com")]
        result = mod.assess("mcpx.drewrypope.com", records, TARGET,
                            ["drewrypope.com"])
        self.assertFalse(result["ready"])
        self.assertIn("explicit CNAME", result["steps"][0])

    def test_wildcard_to_pages_is_takeover_risk(self):
        records = [Record("*.drewrypope.com", "CNAME", TARGET)]
        result = mod.assess("mcpx.drewrypope.com", records, TARGET,
                            ["drewrypope.com"])
        self.assertTrue(any("takeover" in e for e in result["errors"]))

    def test_wrong_cname_target_errors(self):
        records = [Record("mcpx.drewrypope.com", "CNAME", "elsewhere.example")]
        result = mod.assess("mcpx.drewrypope.com", records, TARGET,
                            ["drewrypope.com"])
        self.assertTrue(any("not dezren39.github.io" in e for e in result["errors"]))

    def test_apex_cname_refused(self):
        records = [Record("drewrypope.com", "CNAME", TARGET)]
        result = mod.assess("drewrypope.com", records, TARGET, ["drewrypope.com"])
        self.assertTrue(any("apex" in e for e in result["errors"]))

    def test_verification_covers_immediate_subdomain_only(self):
        records = [Record("a.b.drewrypope.com", "CNAME", TARGET)]
        result = mod.assess("a.b.drewrypope.com", records, TARGET,
                            ["drewrypope.com"])
        self.assertTrue(any("verify" in s for s in result["steps"]))

    def test_https_enforce_waits_for_cert(self):
        records = [Record("mcpx.drewrypope.com", "CNAME", TARGET)]
        early = mod.assess("mcpx.drewrypope.com", records, TARGET,
                           ["drewrypope.com"], cert_ready=False,
                           enforce_https=True)
        self.assertTrue(any("certificate" in e for e in early["errors"]))
        ready = mod.assess("mcpx.drewrypope.com", records, TARGET,
                           ["drewrypope.com"], cert_ready=True)
        self.assertIn("enforce HTTPS", ready["steps"])


if __name__ == "__main__":
    unittest.main()
