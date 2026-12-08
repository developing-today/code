#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_uri_parse::{UriParseError, parse};

#[test]
fn invalid_array_slot_tokens_are_rejected() {
    for bad in [
        "id://local/ns/v1/array/foo",
        "id://local/ns/v1/array/B.abc",
        "id://local/ns/v1/array/~~",
    ] {
        assert_eq!(parse(bad), Err(UriParseError::InvalidArraySlotToken));
    }
}

#[test]
fn noncanonical_percent_spellings_in_byte_slots_are_rejected() {
    for bad in [
        // Lowercase hex %2f instead of %2F
        "id://local/ns/v1/array/b.%2f",
        // Unreserved 'A' (0x41) unnecessarily percent-encoded
        "id://local/ns/v1/array/b.%41",
        // Unreserved '-' (0x2D) unnecessarily percent-encoded
        "id://local/ns/v1/array/b.%2D",
    ] {
        assert_eq!(
            parse(bad),
            Err(UriParseError::NoncanonicalByteSlot),
            "expected NoncanonicalByteSlot for {bad:?}"
        );
    }
}
