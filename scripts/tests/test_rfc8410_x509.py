"""RFC 8410 X.509 tests (#27147). Oracle: RFC 8410 sections 3 and 6."""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rfc8410_x509.py"
spec = importlib.util.spec_from_file_location("rfc8410_x509", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

ED25519 = "1.3.101.112"
X25519 = "1.3.101.110"


def bit_string(content: bytes, unused: int = 0) -> bytes:
    body = bytes([unused]) + content
    if len(body) < 128:
        return bytes([0x03, len(body)]) + body
    return bytes([0x03, 0x81, len(body)]) + body


class AlgorithmIdentifierTest(unittest.TestCase):
    def test_absent_parameters_round_trip(self):
        for oid in mod.ALGORITHMS:
            der = mod.encode_algorithm_identifier(oid)
            self.assertEqual(mod.validate_algorithm_identifier(der), oid)

    def test_explicit_null_rejected(self):
        body = bytes([0x06, 0x03, 0x2B, 0x65, 112, 0x05, 0x00])
        der = bytes([0x30, len(body)]) + body
        with self.assertRaises(ValueError):
            mod.validate_algorithm_identifier(der)

    def test_other_parameters_and_oids_rejected(self):
        body = bytes([0x06, 0x03, 0x2B, 0x65, 112, 0x02, 0x01, 0x05])
        with self.assertRaises(ValueError):
            mod.validate_algorithm_identifier(bytes([0x30, len(body)]) + body)
        body = bytes([0x06, 0x03, 0x2B, 0x65, 99])
        with self.assertRaises(ValueError):
            mod.validate_algorithm_identifier(bytes([0x30, len(body)]) + body)


class SignatureTest(unittest.TestCase):
    def test_raw_signature_accepted(self):
        raw = bytes(range(64))
        self.assertEqual(
            mod.validate_signature_bit_string(bit_string(raw), ED25519), raw
        )
        # A raw signature may legitimately start with 0x30.
        raw30 = b"\x30" + bytes(63)
        self.assertEqual(
            mod.validate_signature_bit_string(bit_string(raw30), ED25519), raw30
        )
        raw448 = bytes(114)
        self.assertEqual(
            mod.validate_signature_bit_string(bit_string(raw448), "1.3.101.113"),
            raw448,
        )

    def test_der_wrapped_and_mis_sized_rejected(self):
        wrapped = b"\x30\x44\x02\x20" + bytes(32) + b"\x02\x20" + bytes(32)
        with self.assertRaises(ValueError):
            mod.validate_signature_bit_string(bit_string(wrapped), ED25519)
        with self.assertRaises(ValueError):
            mod.validate_signature_bit_string(bit_string(bytes(63)), ED25519)
        with self.assertRaises(ValueError):
            mod.validate_signature_bit_string(bit_string(bytes(64), unused=1), ED25519)

    def test_key_agreement_has_no_signature(self):
        with self.assertRaises(ValueError):
            mod.validate_signature_bit_string(bit_string(bytes(64)), X25519)


class PublicKeyTest(unittest.TestCase):
    def test_lengths(self):
        self.assertEqual(
            len(mod.validate_subject_public_key(bit_string(bytes(32)), X25519)), 32
        )
        self.assertEqual(
            len(mod.validate_subject_public_key(bit_string(bytes(57)), "1.3.101.113")),
            57,
        )
        with self.assertRaises(ValueError):
            mod.validate_subject_public_key(bit_string(bytes(31)), X25519)
