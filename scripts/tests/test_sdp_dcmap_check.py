import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from sdp_dcmap_check import (
    apply_negotiation,
    parse_dcmap,
    parse_dcsa,
    parity_ok,
    validate_negotiation,
)


class SdpDcmapTests(unittest.TestCase):
    def test_parse_dcmap_params(self):
        c = parse_dcmap('a=dcmap:0 label="chat" subprotocol="v1"')
        self.assertEqual(c.stream_id, 0)
        self.assertEqual(c.params["label"], "chat")

    def test_parse_dcmap_rejects_garbage(self):
        for line in [
            "a=dcmap:",
            "a=dcmap:99999",
            "a=dcmap:0 label",
            'a=dcmap:0 label="a" label="b"',
            "a=dcmap:0 max-message-size=-1",
        ]:
            with self.assertRaises(ValueError, msg=line):
                parse_dcmap(line)

    def test_parse_dcsa(self):
        self.assertEqual(parse_dcsa("a=dcsa:0 fmtp:x"), (0, "fmtp:x"))
        with self.assertRaises(ValueError):
            parse_dcsa("a=dcsa:0")

    def test_parity_by_role(self):
        self.assertTrue(parity_ok(0, "client"))
        self.assertTrue(parity_ok(1, "server"))
        self.assertFalse(parity_ok(1, "client"))

    def test_valid_negotiation(self):
        offer = ['a=dcmap:0 label="chat"', "a=dcsa:0 fmtp:x"]
        answer = ['a=dcmap:0 label="chat"']
        self.assertEqual(validate_negotiation(offer, answer, "client"), [])

    def test_answer_cannot_invent_or_relabel(self):
        offer = ['a=dcmap:0 label="chat"']
        self.assertTrue(
            validate_negotiation(offer, ['a=dcmap:2 label="chat"'], "client")
        )
        self.assertTrue(
            validate_negotiation(offer, ['a=dcmap:0 label="other"'], "client")
        )

    def test_dcep_collision_rejected(self):
        offer = ['a=dcmap:0 label="chat"']
        errors = validate_negotiation(offer, offer, "client", dcep_stream_ids={0})
        self.assertTrue(any("DCEP" in e for e in errors))

    def test_dcsa_unknown_stream_rejected(self):
        offer = ['a=dcmap:0 label="chat"', "a=dcsa:4 fmtp:x"]
        self.assertTrue(validate_negotiation(offer, [], "client"))

    def test_atomic_rollback(self):
        current = {2: parse_dcmap('a=dcmap:2 label="old"')}
        offer = ['a=dcmap:0 label="chat"']
        bad_answer = ['a=dcmap:0 label="chat"', 'a=dcmap:1 label="x"']
        self.assertEqual(
            apply_negotiation(current, offer, bad_answer, "client"), current
        )
        good = apply_negotiation(current, offer, offer, "client")
        self.assertEqual(sorted(good), [0, 2])


if __name__ == "__main__":
    unittest.main()
