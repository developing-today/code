"""Policy authority, exact object pin and no-fallback oracles."""
import tempfile
from pathlib import Path
import unittest
from unittest.mock import patch

from collection import Collection, cid, encode
import signed_names
import verify_signed_names


ALICE, BOB = "a" * 64, "b" * 64


def opened(owner, policy, expiry="101"):
    return {
        "schema": "id.graph-export/v1", "record": cid(b"record"), "graph": owner,
        "context": "id/graph-names/v1", "key": owner, "signer": owner,
        "suite": "ed25519", "domain": "id/graph-record", "source_record": None,
        "subject": None, "predecessor": None,
        "triples": [[
            {"kind": "typed", "tag": 1, "hex": owner},
            {"kind": "typed", "tag": 1, "hex": ("id/names-until/" + expiry).encode().hex()},
            {"kind": "content", "id": policy},
        ]],
    }


class SignedNames(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.collection = Collection(self.root / "sender")
        self.addCleanup(self.collection.close)
        self.target = self.add(b"application", "bytes")
        self.policy = self.add(encode({ALICE: [
            {"layer": "personal", "bindings": {"chat": self.target}},
            {"layer": "defaults", "bindings": {"checkers": self.target}},
        ]}), "json")
        self.pin = self.add(b"record", "record")

    def add(self, data, fmt):
        path = self.root / "data"
        path.write_bytes(data)
        return self.collection.add(path, fmt=fmt)

    def test_complete_transfer_and_expiry(self):
        path = self.root / "pack"
        self.collection.pack(path, True)
        other = Collection(self.root / "receiver", 0)
        self.addCleanup(other.close)
        other.unpack(path)
        record = opened(ALICE, self.policy)
        with patch("signed_names._run", return_value=encode(record)) as call:
            with patch("signed_names.time.time", return_value=100):
                for name in ["chat", "checkers"]:
                    self.assertEqual(signed_names.lookup(other, ALICE, self.pin, name, "verify"),
                                     self.target)
                    self.assertEqual(call.call_args.args[1], b"record")
                self.assertIsNone(signed_names.lookup(other, ALICE, self.pin, "other", "verify"))
                with self.assertRaises(ValueError):
                    signed_names.lookup(other, BOB, self.pin, "chat", "verify")
            with patch("signed_names.time.time", return_value=101), self.assertRaises(ValueError):
                signed_names.lookup(other, ALICE, self.pin, "chat", "verify")

    def test_wrong_authority_or_record_shape(self):
        valid = opened(ALICE, self.policy)
        for field in ("record", "graph", "key", "signer", "domain", "context", "suite",
                      "subject", "source_record", "predecessor", "schema"):
            with self.subTest(field=field), self.assertRaises(ValueError):
                signed_names._binding(valid | {field: BOB}, cid(b"record"), ALICE, 100)
        for expiry in ["00101", "-1", "101x", "9" * 20]:
            with self.assertRaises(ValueError):
                signed_names._binding(opened(ALICE, self.policy, expiry), cid(b"record"), ALICE, 1)
        row = valid["triples"][0]
        for rows in ([], [row, row], [row[:2]], [[row[0], row[1], row[2] | {"kind": "envelope"}]]):
            with self.assertRaises(ValueError):
                signed_names._binding(valid | {"triples": rows}, cid(b"record"), ALICE, 100)

    def test_non_string_owner_and_expiry_are_value_errors(self):
        # Boundary oracle: malformed types fail closed as ValueError, never
        # leak TypeError from re.fullmatch or the expiry comparison.
        for owner in (123, b"a" * 64, None):
            with self.subTest(owner=owner), self.assertRaises(ValueError):
                signed_names._owner(owner)
        for expiry, now in ((4102444800, 100), (None, 100),
                            ("4102444800", "100"), ("4102444800", None),
                            ("4102444800", True)):
            with self.subTest(expiry=expiry, now=now), self.assertRaises(ValueError):
                signed_names._expiry(expiry, now)

    def test_non_path_signer_verifier_and_key_file_are_value_errors(self):
        # Boundary oracle (#23443): executable/key paths fail closed as
        # ValueError, never TypeError from Path() or cwd for "".
        with patch("signed_names._run") as call:
            for bad in (None, 123, b"sign", [], "", "  "):
                with self.subTest(bad=bad), self.assertRaises(ValueError):
                    signed_names.sign(self.collection, self.policy, ALICE,
                                      "4102444800", bad, "seed")
                with self.subTest(bad=bad), self.assertRaises(ValueError):
                    signed_names.sign(self.collection, self.policy, ALICE,
                                      "4102444800", "sign", bad)
                with self.subTest(bad=bad), self.assertRaises(ValueError):
                    signed_names.lookup(self.collection, ALICE, self.pin,
                                        "chat", bad)
            call.assert_not_called()

    def test_malformed_collection_is_a_value_error(self):
        # Oracle (BE757): sign/lookup refuse a malformed collection up
        # front with ValueError, never AttributeError.
        import time
        expires = str(int(time.time()) + 600)
        for bad in (None, object()):
            with self.assertRaises(ValueError):
                signed_names.sign(bad, cid(b"x"), ALICE, expires, "signer", "key")
            with self.assertRaises(ValueError):
                signed_names.lookup(bad, ALICE, cid(b"x"), "chat", "verifier")
    def test_verify_signed_names_argument_shapes(self):
        # Oracle (BE757): verify() validates root/signer/verifier up front
        # with ValueError, never TypeError from path arithmetic/subprocess.
        for args in ((123, "s", "v"), (None, "s", "v"), (b"/tmp", "s", "v"),
                     ("/tmp", 123, "v"), ("/tmp", "s", None),
                     ("/tmp", "", "v"), ("/tmp", "s", "")):
            with self.assertRaises(ValueError):
                verify_signed_names.verify(*args)

    def test_references_cannot_impersonate_an_owner(self):
        path = self.root / "refs"
        self.collection.pack(path)
        other = Collection(self.root / "receiver")
        self.addCleanup(other.close)
        other.unpack(path)
        with patch("signed_names._run") as call:
            with self.assertRaises(ValueError):
                signed_names.lookup(other, ALICE, self.pin, "chat", "verify")
            with self.assertRaises(ValueError):
                signed_names.sign(self.collection, self.policy, BOB, "4102444800", "sign", "seed")
            call.assert_not_called()
