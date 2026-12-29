#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::array_address::{ArrayAddress, DecodeError};

#[test]
fn bad_tokens_are_rejected() {
    for bad in [
        "foo", "B.abc", "~~", "~/", "/~", "b.ok/", "b.ok//~", "x.123",
    ] {
        assert_eq!(
            ArrayAddress::from_uri_tokens(bad),
            Err(DecodeError::BadToken),
            "expected BadToken for {bad:?}"
        );
    }
}

#[test]
fn malformed_percent_escapes_and_reserved_raw_chars_are_rejected() {
    for bad in [
        "b.%",
        "b.%2",
        "b.%2G",
        "b.%ZZ",
        "b.hello world",
        "b.a?b",
        "b.a#b",
        "b.a+b",
        "b.a:b",
    ] {
        assert_eq!(
            ArrayAddress::from_uri_tokens(bad),
            Err(DecodeError::BadPercentEscape),
            "expected BadPercentEscape for {bad:?}"
        );
    }
}
