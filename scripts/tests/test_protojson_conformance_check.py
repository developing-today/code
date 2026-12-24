import sys, pathlib, unittest
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
from protojson_conformance_check import *

SCHEMA = {"id": "int64", "count": "uint64", "small": "int32",
          "ratio": "double", "meta": "google.protobuf.Value",
          "at": "google.protobuf.Timestamp",
          "ttl": "google.protobuf.Duration", "blob": "bytes",
          "wrapped": "google.protobuf.Any", "ok": "bool"}

GOOD = {"id": "9007199254740993", "count": "18446744073709551615",
        "small": -5, "ratio": 1.5, "meta": {"tags": ["a"], "n": None},
        "at": "2026-12-24T17:00:00.123456789Z", "ttl": "-3.500s",
        "blob": "aGk=", "ok": True,
        "wrapped": {"@type": "type.googleapis.com/pkg.Msg", "v": 1}}

class T(unittest.TestCase):
    def test_good_message(self):
        self.assertEqual(validate_message(SCHEMA, GOOD), [])

    def test_int64_must_be_quoted(self):
        # 2^53+1 as a JSON number has already lost precision.
        self.assertTrue(validate_message(
            SCHEMA, dict(GOOD, id=9007199254740993)))
        self.assertEqual(decode_int64("9007199254740993"), 9007199254740993)

    def test_int64_range_and_form(self):
        self.assertEqual(encode_int64(-(2 ** 63)), "-9223372036854775808")
        with self.assertRaises(ValueError):
            encode_int64(2 ** 63)
        with self.assertRaises(ValueError):
            decode_int64("01")
        with self.assertRaises(ValueError):
            decode_int64("-1", "uint64")
        self.assertEqual(decode_int64("18446744073709551615", "uint64"),
                         2 ** 64 - 1)

    def test_value_rejects_nan_infinity(self):
        for bad in (float("nan"), float("inf"), float("-inf"),
                    {"x": [1, float("nan")]}):
            self.assertTrue(validate_value(bad), bad)
        self.assertEqual(validate_value(
            {"a": [1, "s", True, None, {"b": 2.5}]}), [])

    def test_double_allows_special_strings(self):
        for special in ("NaN", "Infinity", "-Infinity"):
            self.assertEqual(validate_field("double", special), [])
        self.assertTrue(validate_field("double", "nan"))
        self.assertTrue(validate_field("double", True))

    def test_timestamp_duration_forms(self):
        self.assertEqual(validate_field(
            "google.protobuf.Timestamp", "2026-01-01T00:00:00Z"), [])
        self.assertTrue(validate_field(
            "google.protobuf.Timestamp", "2026-01-01 00:00:00"))
        self.assertTrue(validate_field(
            "google.protobuf.Timestamp", "2026-13-01T00:00:00Z"))
        self.assertEqual(validate_field(
            "google.protobuf.Duration", "0.000000001s"), [])
        self.assertTrue(validate_field("google.protobuf.Duration", "3.5"))

    def test_any_envelope_and_bytes(self):
        self.assertTrue(validate_field("google.protobuf.Any", {"v": 1}))
        self.assertTrue(validate_field(
            "google.protobuf.Any", {"@type": "pkg.Msg"}))
        self.assertTrue(validate_field("bytes", "not!base64"))
        self.assertEqual(validate_field("bytes", "aGk="), [])

    def test_unknown_field_rejected(self):
        self.assertTrue(validate_message(SCHEMA, dict(GOOD, extra=1)))

    def test_int32_number_bounds(self):
        self.assertEqual(validate_field("int32", 2 ** 31 - 1), [])
        self.assertTrue(validate_field("int32", 2 ** 31))
        self.assertTrue(validate_field("uint32", -1))
        self.assertTrue(validate_field("int32", "5"))

if __name__ == "__main__":
    unittest.main()
