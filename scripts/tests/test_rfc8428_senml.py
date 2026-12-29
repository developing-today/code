"""RFC 8428 SenML tests (#27148). Oracle: RFC 8428 sections 5-6."""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rfc8428_senml.py"
spec = importlib.util.spec_from_file_location("rfc8428_senml", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class LabelMappingTest(unittest.TestCase):
    def test_table(self):
        self.assertEqual(mod.CBOR_LABELS["bs"], -6)
        self.assertEqual(mod.CBOR_LABELS["bn"], -2)
        self.assertEqual(mod.CBOR_LABELS["bver"], -1)
        self.assertEqual(mod.CBOR_LABELS["n"], 0)
        self.assertEqual(mod.CBOR_LABELS["vd"], 8)
        self.assertEqual(len(mod.CBOR_LABELS), len(mod.JSON_LABELS))

    def test_round_trip_and_unknown(self):
        record = {"bn": "urn:dev:", "n": "temp", "v": 21.5}
        self.assertEqual(mod.from_cbor_labels(mod.to_cbor_labels(record)), record)
        with self.assertRaises(ValueError):
            mod.to_cbor_labels({"bogus": 1})
        with self.assertRaises(ValueError):
            mod.from_cbor_labels({99: 1})


class ResolveTest(unittest.TestCase):
    def test_base_propagation_left_to_right(self):
        out = mod.resolve(
            [
                {"bn": "urn:dev:1/", "bt": 1000, "bu": "Cel", "n": "temp", "v": 20},
                {"n": "hum", "t": 5, "v": 40, "u": "%RH"},
                {"bn": "urn:dev:2/", "n": "temp", "v": 19},
            ]
        )
        self.assertEqual(
            out[0], {"n": "urn:dev:1/temp", "t": 1000, "u": "Cel", "v": 20}
        )
        self.assertEqual(out[1]["n"], "urn:dev:1/hum")
        self.assertEqual(out[1]["t"], 1005)
        self.assertEqual(out[1]["u"], "%RH")
        self.assertEqual(out[2]["n"], "urn:dev:2/temp")
        self.assertEqual(out[2]["t"], 1000)  # bt still in force

    def test_base_value_and_sum(self):
        out = mod.resolve(
            [
                {"bv": 10, "bs": 100, "v": 1, "s": 2},
                {"v": 5},
                {"bv": 20, "n": "x"},
            ]
        )
        self.assertEqual((out[0]["v"], out[0]["s"]), (11, 102))
        self.assertEqual(out[1]["v"], 15)
        self.assertEqual(out[2]["v"], 20)  # bv alone is the value

    def test_multiple_values_rejected(self):
        with self.assertRaises(ValueError):
            mod.resolve([{"v": 1, "vs": "x"}])


class VdTest(unittest.TestCase):
    def test_unpadded_base64url(self):
        self.assertEqual(mod.decode_vd("aGVsbG8"), b"hello")
        self.assertEqual(mod.decode_vd("-_8"), b"\xfb\xff")
        out = mod.resolve([{"n": "blob", "vd": "aGVsbG8"}])
        self.assertEqual(out[0]["vd"], b"hello")

    def test_padded_and_standard_alphabet_rejected(self):
        for bad in ("aGVsbG8=", "aGVs+bG8", "aGVs/bG8", "a"):
            with self.assertRaises(ValueError, msg=bad):
                mod.decode_vd(bad)
