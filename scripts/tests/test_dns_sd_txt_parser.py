import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from dns_sd_txt_parser import (
    encode_txt_record,
    identity_key,
    parse_txt_record,
    service_identity,
    validate_persisted_record,
)


class T(unittest.TestCase):
    def test_missing_empty_zero_equivalent(self):
        self.assertEqual(parse_txt_record(None), {})
        self.assertEqual(parse_txt_record(b""), {})
        self.assertEqual(parse_txt_record(b"\x00"), {})

    def test_equals_leading_ignored(self):
        self.assertEqual(parse_txt_record(b"\x04=bad\x05key=v"), {"key": b"v"})

    def test_boolean_vs_empty_value(self):
        self.assertEqual(
            parse_txt_record(b"\x04flag\x04key="), {"flag": None, "key": b""}
        )

    def test_keys_case_insensitive_first_wins(self):
        self.assertEqual(parse_txt_record(b"\x05Key=1\x05KEY=2"), {"key": b"1"})

    def test_value_may_contain_equals(self):
        self.assertEqual(parse_txt_record(b"\x07a=b=c=d"), {"a": b"b=c=d"})

    def test_truncated_rejected(self):
        with self.assertRaises(ValueError):
            parse_txt_record(b"\x09short")

    def test_round_trip_and_empty_encoding(self):
        attrs = {"path": b"/print", "flag": None}
        self.assertEqual(parse_txt_record(encode_txt_record(attrs)), attrs)
        self.assertEqual(encode_txt_record({}), b"\x00")

    def test_full_identity_persisted(self):
        name = service_identity("Office Printer", "_ipp._tcp", "local")
        self.assertEqual(name, "Office Printer._ipp._tcp.local")
        self.assertEqual(identity_key(name), "office printer._ipp._tcp.local")
        self.assertEqual(validate_persisted_record({"name": name}), [])

    def test_ip_port_only_rejected_and_bad_service(self):
        self.assertTrue(validate_persisted_record({"ip": "192.0.2.1", "port": 631}))
        with self.assertRaises(ValueError):
            service_identity("x", "ipp", "local")


if __name__ == "__main__":
    unittest.main()
