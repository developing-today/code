import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from mime_rfc2045_compliance import (
    check_transfer_encoding, compliance_check, decode_quoted_printable,
    parse_content_type)

class T(unittest.TestCase):
    def test_case_insensitive_type_and_params(self):
        self.assertEqual(parse_content_type('TEXT/Plain; CHARSET="UTF-8"'),
                         ("text", "plain", {"charset": "UTF-8"}))
    def test_subtype_mandatory(self):
        for bad in ("text", "text/", "/plain", ""):
            with self.assertRaises(ValueError):
                parse_content_type(bad)
    def test_param_without_equals_rejected(self):
        with self.assertRaises(ValueError):
            parse_content_type("text/plain; charset")
    def test_qp_soft_break_stripped_hard_kept(self):
        self.assertEqual(decode_quoted_printable(b"ab=\r\ncd\r\nef"),
                         b"abcd\r\nef")
        self.assertEqual(decode_quoted_printable(b"ab=\ncd"), b"abcd")
    def test_qp_hex_and_invalid_escape(self):
        self.assertEqual(decode_quoted_printable(b"caf=C3=A9"), "café".encode())
        with self.assertRaises(ValueError):
            decode_quoted_printable(b"bad=ZZ")
    def test_transport_domain_passthrough(self):
        self.assertEqual(check_transfer_encoding("Base64", "7bit"),
                         ("base64", []))
        self.assertEqual(check_transfer_encoding("x-custom", "7bit")[1], [])
    def test_binary_cannot_cross_7bit_domain(self):
        _, errors = check_transfer_encoding("binary", "7bit")
        self.assertTrue(errors)
        self.assertEqual(check_transfer_encoding("binary", "binary")[1], [])
    def test_compliance_check_good_and_bad_version(self):
        self.assertEqual(compliance_check(
            {"Content-Type": "text/html", "MIME-Version": "1.0"}), [])
        self.assertTrue(compliance_check({"MIME-Version": "2.0"}))
    def test_compliance_check_bad_content_type(self):
        self.assertTrue(compliance_check({"Content-Type": "text"}))
if __name__ == "__main__":
    unittest.main()
