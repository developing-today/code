#!/usr/bin/env python3
"""ID wire format guard (#5674, postcard schema + adapters).

One canonical postcard wire schema for every ID message type, a
complete envelope, defined error behaviour (never silent coercion),
version negotiation settling on the highest mutually supported
version, additive-optional forward compatibility with unknown
extensions preserved when relaying, breaking changes only via a
major bump with a dual-stack window, golden vectors per type and
version, and adapters carrying the same payloads unchanged.
"""

MESSAGE_TYPES = {
    "envelope",
    "handshake",
    "direct",
    "relay",
    "control",
    "error",
    "capability-negotiation",
}
ENVELOPE_FIELDS = {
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
}


def evaluate(snap):
    f = []
    if snap.get("wire_schema") != "canonical-postcard":
        f.append("schema-not-canonical-postcard")
    if set(snap.get("message_types") or []) != MESSAGE_TYPES:
        f.append("message-type-coverage-incomplete")
    if set(snap.get("envelope_fields") or []) != ENVELOPE_FIELDS:
        f.append("envelope-fields-incomplete")
    for key, name in (
        ("unknown_discriminator_error", "unknown-discriminator-coerced"),
        ("truncated_frame_error", "truncated-frame-coerced"),
        ("oversized_payload_error", "oversized-payload-coerced"),
    ):
        if not snap.get(key):
            f.append(name)
    if snap.get("negotiation") != "highest-mutual":
        f.append("negotiation-not-highest-mutual")
    if not snap.get("additive_optional_ignorable"):
        f.append("additive-optional-not-ignorable")
    if not snap.get("relay_preserves_unknown_extensions"):
        f.append("relay-drops-unknown-extensions")
    if snap.get("breaking_change") and not (
        snap.get("major_bump") and snap.get("dual_stack_window")
    ):
        f.append("breaking-change-without-major-dual-stack")
    if not snap.get("golden_vectors_per_type_version"):
        f.append("golden-vectors-missing")
    if not snap.get("adapters_carry_payload_unchanged"):
        f.append("adapter-mutates-payload")
    if not snap.get("relay_proxy_first_class"):
        f.append("relay-proxy-adhoc")
    return f


def _self_check():
    ok = {
        "wire_schema": "canonical-postcard",
        "message_types": sorted(MESSAGE_TYPES),
        "envelope_fields": sorted(ENVELOPE_FIELDS),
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
    assert evaluate(ok) == []
    assert "relay-drops-unknown-extensions" in evaluate(
        dict(ok, relay_preserves_unknown_extensions=False)
    )
    print("id_wire_format_guard self-check OK")


if __name__ == "__main__":
    _self_check()
