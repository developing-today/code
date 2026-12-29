#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::error::Error;

use id_core::array_address::DecodeError;

#[test]
fn all_decode_error_variants_format_distinct_messages_and_implement_error() {
    let variants = [
        (DecodeError::BadVersion(7), "version 7"),
        (DecodeError::Truncated, "truncated"),
        (DecodeError::TrailingBytes, "trailing"),
        (DecodeError::UnknownTag(9), "tag 9"),
        (DecodeError::TooLarge, "too large"),
        (DecodeError::BadToken, "token"),
        (DecodeError::BadPercentEscape, "percent"),
    ];

    for (err, expected_substr) in variants {
        let msg = err.to_string();
        assert!(
            msg.contains(expected_substr),
            "expected {msg:?} to contain {expected_substr:?}"
        );
        let dyn_err: &dyn Error = &err;
        assert!(dyn_err.source().is_none());
    }
}
