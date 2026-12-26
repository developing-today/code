import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from id_wire_format_guard import evaluate

OK = {
    "wire_schema": "canonical-postcard",
    "message_types": [
        "envelope",
        "handshake",
        "direct",
        "relay",
        "control",
        "error",
        "capability-negotiation",
    ],
    "envelope_fields": [
        "schema-major",
        "schema-minor",
        "discriminator",
        "sender",
        "recipient",
        "sequence",
        "timestamp",
        "payload-length",
        "flags",
        "extensions",
    ],
    "unknown_discriminator_error": True,
    "truncated_frame_error": True,
    "oversized_payload_error": True,
    "negotiation": "highest-mutual",
    "additive_optional_ignorable": True,
    "relay_preserves_unknown_extensions": True,
    "breaking_change": False,
    "major_bump": False,
    "dual_stack_window": False,
    "golden_vectors_per_type_version": True,
    "adapters_carry_payload_unchanged": True,
    "relay_proxy_first_class": True,
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_schema(self):
        self.assertIn(
            "schema-not-canonical-postcard", evaluate(dict(OK, wire_schema="json"))
        )

    def test_types(self):
        self.assertIn(
            "message-type-coverage-incomplete",
            evaluate(dict(OK, message_types=["direct"])),
        )

    def test_envelope(self):
        self.assertIn(
            "envelope-fields-incomplete",
            evaluate(dict(OK, envelope_fields=["discriminator"])),
        )

    def test_coercion(self):
        self.assertIn(
            "unknown-discriminator-coerced",
            evaluate(dict(OK, unknown_discriminator_error=False)),
        )

    def test_negotiation(self):
        self.assertIn(
            "negotiation-not-highest-mutual", evaluate(dict(OK, negotiation="lowest"))
        )

    def test_relay_drop(self):
        self.assertIn(
            "relay-drops-unknown-extensions",
            evaluate(dict(OK, relay_preserves_unknown_extensions=False)),
        )

    def test_vectors(self):
        self.assertIn(
            "golden-vectors-missing",
            evaluate(dict(OK, golden_vectors_per_type_version=False)),
        )


if __name__ == "__main__":
    unittest.main()
