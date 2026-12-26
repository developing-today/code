import sys, os, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from cose_countersign_v2 import (
    countersign_structure,
    validate_countersignatures,
    self_check,
)


class T(unittest.TestCase):
    def test_self(self):
        self.assertTrue(self_check())

    def test_structure_full(self):
        self.assertEqual(
            countersign_structure(b"\xa1", b"\xa2", b"aad", b"pay"),
            ["Countersignature", b"\xa1", b"\xa2", b"aad", b"pay"],
        )

    def test_structure_zero(self):
        self.assertEqual(
            countersign_structure(b"\xa1", None, b"", b"pay", abbreviated=True),
            ["Countersignature0", b"\xa1", b"", b"pay"],
        )

    def test_structure_type_error(self):
        with self.assertRaises(TypeError):
            countersign_structure("x", b"\xa1", b"", b"pay")

    def test_ok_full_and_zero(self):
        self.assertEqual(
            validate_countersignatures({}, {11: [b"\xa1", {}, b"\x01"]}), []
        )
        self.assertEqual(validate_countersignatures({}, {12: b"\x01\x02"}), [])

    def test_protected_placement_rejected(self):
        f = validate_countersignatures(
            {11: [b"\xa1", {}, b"\x01"], 12: b"\x01"}, {12: b"\x01"}
        )
        self.assertEqual(len([x for x in f if "protected header" in x]), 2)

    def test_bad_shapes_and_absent(self):
        self.assertTrue(validate_countersignatures({}, {11: b"\x01"}))
        self.assertTrue(validate_countersignatures({}, {12: [b"\x01"]}))
        self.assertTrue(validate_countersignatures({}, {11: [b"\xa1", {}, b""]}))
        self.assertTrue(validate_countersignatures({}, {}))

    def test_policy_short_tag_and_encrypted(self):
        ok = {11: [b"\xa1", {}, b"\x01"]}
        self.assertTrue(
            any(
                "short-tag" in f
                for f in validate_countersignatures({}, ok, mac_tag_bits=64)
            )
        )
        self.assertEqual(validate_countersignatures({}, ok, mac_tag_bits=128), [])
        self.assertTrue(
            any(
                "encrypted" in f
                for f in validate_countersignatures({}, ok, encrypted=True)
            )
        )


if __name__ == "__main__":
    unittest.main()
