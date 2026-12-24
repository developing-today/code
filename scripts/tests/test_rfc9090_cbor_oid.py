"""RFC 9090 CBOR OID tests (#27063). Oracle: RFC 9090 tags 110/111 and
the BER base-128 subidentifier encoding it wraps."""
import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rfc9090_cbor_oid.py"
spec = importlib.util.spec_from_file_location("rfc9090_cbor_oid", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class Rfc9090Test(unittest.TestCase):
    def test_known_oid_encoding(self):
        # 1.2.840.113549 (rsaEncryption arc prefix): first subid 42,
        # 840 = 0x86 0x48, 113549 = 0x86 0xF7 0x0D.
        content = mod.oid_to_content([1, 2, 840, 113549])
        self.assertEqual(content, bytes([42, 0x86, 0x48, 0x86, 0xF7, 0x0D]))
        self.assertEqual(mod.content_to_oid(content), [1, 2, 840, 113549])

    def test_first_arc_factoring(self):
        for arcs in ([0, 0], [0, 39], [1, 39], [2, 40], [2, 999], [2, 0, 0]):
            self.assertEqual(
                mod.content_to_oid(mod.oid_to_content(arcs)), arcs, arcs
            )
        for arcs in ([3, 0], [0, 40], [1, 40], [1], [1, -1]):
            with self.assertRaises(mod.OidError, msg=str(arcs)):
                mod.oid_to_content(arcs)

    def test_minimal_sdnv_enforced(self):
        # Leading 0x80 is a zero 7-bit group: non-minimal.
        with self.assertRaises(mod.OidError):
            mod.content_to_oid(bytes([42, 0x80, 0x01]))
        with self.assertRaises(mod.OidError):
            mod.decode_sdnvs(bytes([0x80, 0x80, 0x01]))
        # Truncated continuation.
        with self.assertRaises(mod.OidError):
            mod.decode_sdnvs(bytes([0x86]))
        # Empty content.
        with self.assertRaises(mod.OidError):
            mod.content_to_oid(b"")
        # Minimal forms of the same values are accepted.
        self.assertEqual(mod.decode_sdnvs(bytes([0x01])), [1])
        self.assertEqual(mod.decode_sdnvs(bytes([0x81, 0x00])), [128])

    def test_tagged_round_trip(self):
        wire = mod.encode_tagged_oid([1, 2, 840, 113549, 1, 1, 1])
        # Tag 111 = 0xD8 0x6F, then definite byte string.
        self.assertEqual(wire[:2], bytes([0xD8, 0x6F]))
        self.assertEqual(
            mod.decode_tagged(wire), ("oid", [1, 2, 840, 113549, 1, 1, 1])
        )
        wire = mod.encode_tagged_relative_oid([840, 113549])
        self.assertEqual(wire[:2], bytes([0xD8, 0x6E]))  # tag 110
        self.assertEqual(
            mod.decode_tagged(wire), ("relative-oid", [840, 113549])
        )

    def test_nonminimal_heads_and_indefinite_refused(self):
        content = mod.oid_to_content([1, 2, 3])
        # Tag 111 in a 2-byte argument (0xD9 0x00 0x6F): non-minimal.
        bad_tag = bytes([0xD9, 0x00, 0x6F, 0x40 | len(content)]) + content
        with self.assertRaises(mod.OidError):
            mod.decode_tagged(bad_tag)
        # Byte-string length in long form for a short string.
        bad_len = bytes([0xD8, 0x6F, 0x58, len(content)]) + content
        with self.assertRaises(mod.OidError):
            mod.decode_tagged(bad_len)
        # Indefinite-length byte string.
        indefinite = bytes([0xD8, 0x6F, 0x5F]) + content + b"\xff"
        with self.assertRaises(mod.OidError):
            mod.decode_tagged(indefinite)

    def test_wrong_tag_type_and_trailing_bytes(self):
        wire = mod.encode_tagged_oid([1, 2, 3])
        with self.assertRaises(mod.OidError):
            mod.decode_tagged(wire + b"\x00")
        with self.assertRaises(mod.OidError):
            mod.decode_tagged(bytes([0xD8, 0x20, 0x43]) + b"abc")  # tag 32
        with self.assertRaises(mod.OidError):
            mod.decode_tagged(bytes([0xD8, 0x6F, 0x03]))  # uint content
        with self.assertRaises(mod.OidError):
            mod.decode_tagged(wire[:-1])  # truncated content


if __name__ == "__main__":
    unittest.main()
