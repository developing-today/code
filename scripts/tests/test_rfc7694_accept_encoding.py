import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rfc7694_accept_encoding import (
    evaluate_request,
    format_accept_encoding,
    negotiate,
    parse_accept_encoding,
)


class Rfc7694Test(unittest.TestCase):
    def test_parse_qvalues_and_case(self):
        self.assertEqual(
            [("gzip", 1.0), ("br", 0.8), ("identity", 0.0)],
            parse_accept_encoding("GZip, br;q=0.8, identity;q=0"),
        )
        self.assertEqual([], parse_accept_encoding(""))

    def test_parse_rejects_bad_qvalue_and_duplicates(self):
        for value in ("gzip;q=1.5", "gzip;q=abc", "gzip, gzip", "gz ip"):
            with self.assertRaises(ValueError, msg=value):
                parse_accept_encoding(value)

    def test_negotiate_highest_q_server_tiebreak(self):
        self.assertEqual(
            "br", negotiate("gzip;q=0.5, br;q=0.9", ["gzip", "br"])
        )
        self.assertEqual(
            "gzip", negotiate("gzip, br", ["gzip", "br"])
        )

    def test_negotiate_q0_and_wildcard(self):
        self.assertEqual(
            "br", negotiate("gzip;q=0, *;q=0.5", ["gzip", "br"])
        )
        self.assertIsNone(negotiate("*;q=0", ["gzip", "identity"]))
        self.assertEqual(
            "identity", negotiate("*;q=0, identity;q=0.5", ["gzip", "identity"])
        )

    def test_identity_acceptable_unless_refused(self):
        self.assertEqual("identity", negotiate("gzip;q=0", ["gzip", "identity"]))
        self.assertIsNone(
            negotiate("identity;q=0, gzip;q=0", ["gzip", "identity"])
        )

    def test_evaluate_request_415_advertises(self):
        accepted, status, headers = evaluate_request("zstd", ["gzip", "br"])
        self.assertFalse(accepted)
        self.assertEqual(415, status)
        self.assertEqual("gzip, br", headers["Accept-Encoding"])
        for coding in (None, "", "identity", "GZIP"):
            accepted, status, _ = evaluate_request(coding, ["gzip", "br"])
            self.assertTrue(accepted, coding)
            self.assertEqual(200, status)

    def test_format_dedupes_and_validates(self):
        self.assertEqual("gzip, br", format_accept_encoding(["GZip", "br", "gzip"]))
        with self.assertRaises(ValueError):
            format_accept_encoding(["not a token"])


if __name__ == "__main__":
    unittest.main()
