import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rfc9083_rdap.py"
spec = importlib.util.spec_from_file_location("rfc9083_rdap", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


VALID = {
    "objectClassName": "domain",
    "rdapConformance": ["rdap_level_0"],
    "ldhName": "example.com",
    "links": [
        {
            "value": "https://rdap.example/domain/example.com",
            "rel": "self",
            "href": "https://rdap.example/domain/example.com",
        }
    ],
    "events": [{"eventAction": "registration", "eventDate": "1995-08-14T04:00:00Z"}],
    "publicIds": [{"type": "IANA Registrar ID", "identifier": "292"}],
}


class RdapTest(unittest.TestCase):
    def test_valid_response(self):
        self.assertEqual(mod.validate_response(VALID), [])
        self.assertTrue(mod.has_self_link(VALID))

    def test_absent_self_link_and_optionals_ok(self):
        minimal = {"objectClassName": "entity", "handle": "X1"}
        self.assertEqual(mod.validate_response(minimal), [])
        self.assertFalse(mod.has_self_link(minimal))

    def test_missing_object_class_name(self):
        errors = mod.validate_response({"handle": "X1"})
        self.assertTrue(any("objectClassName" in e for e in errors))

    def test_wrong_case_member_flagged(self):
        errors = mod.validate_response({"ObjectClassName": "domain"})
        self.assertTrue(any("case-sensitive" in e for e in errors))

    def test_link_event_publicid_required_members(self):
        bad = {
            "objectClassName": "domain",
            "links": [{"rel": "self"}],
            "events": [{"eventAction": "registration"}],
            "publicIds": [{"type": "x"}],
        }
        errors = mod.validate_response(bad)
        self.assertEqual(len(errors), 4)  # value, href, eventDate, identifier

    def test_conformance_must_be_string_array(self):
        errors = mod.validate_response(
            {"objectClassName": "domain", "rdapConformance": "rdap_level_0"}
        )
        self.assertTrue(any("rdapConformance" in e for e in errors))


if __name__ == "__main__":
    unittest.main()
