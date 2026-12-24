"""HTTP 501/405/505 conformance tests (#25893)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "http_501_505.py"
spec = importlib.util.spec_from_file_location("http_501_505", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)

IMPLEMENTED = {"GET", "HEAD", "POST", "PUT", "DELETE", "OPTIONS"}


class Http501505Test(unittest.TestCase):
    def test_dispatchable_method_passes(self):
        self.assertIsNone(mod.classify_method("GET", IMPLEMENTED, {"GET", "HEAD"}))

    def test_unrecognized_method_is_501_not_405(self):
        resp = mod.classify_method("FROBNICATE", IMPLEMENTED, {"GET"})
        self.assertEqual(resp["status"], 501)

    def test_known_but_unimplemented_is_501(self):
        resp = mod.classify_method("TRACE", IMPLEMENTED, {"GET"})
        self.assertEqual(resp["status"], 501)

    def test_recognized_but_disallowed_is_405_with_allow(self):
        resp = mod.classify_method("DELETE", IMPLEMENTED, {"GET", "HEAD"})
        self.assertEqual(resp["status"], 405)
        self.assertEqual(resp["allow"], "GET, HEAD")

    def test_invalid_method_token_is_400(self):
        self.assertEqual(
            mod.classify_method("GE T", IMPLEMENTED, {"GET"})["status"], 400
        )

    def test_http_1x_versions_pass(self):
        self.assertIsNone(mod.classify_version("HTTP/1.0"))
        self.assertIsNone(mod.classify_version("HTTP/1.1"))

    def test_unsupported_major_is_505_with_diagnostic(self):
        for version in ("HTTP/2.0", "HTTP/3.0", "HTTP/0.9"):
            resp = mod.classify_version(version)
            self.assertEqual(resp["status"], 505)
            self.assertIn("HTTP/1.1", resp["supported"])

    def test_malformed_version_is_400_and_cacheability(self):
        self.assertEqual(mod.classify_version("HTP/1.1")["status"], 400)
        self.assertTrue(mod.cacheable(501))
        self.assertTrue(mod.cacheable(405))
        self.assertFalse(mod.cacheable(505))


if __name__ == "__main__":
    unittest.main()
