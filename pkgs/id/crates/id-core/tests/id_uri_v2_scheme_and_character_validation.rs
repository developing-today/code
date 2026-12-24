#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_uri_v2::{IdUriV2, IdUriV2Error};

#[test]
fn empty_whitespace_control_and_non_ascii_fail_as_invalid_character() {
    for bad in [
        "",
        "id://node.example/a b",
        "id://node.example/a\tb",
        "id://node.example/a\nb",
        "id://node.example/a\x00b",
        "id://node.example/a\x7fb",
        "id://node.example/caf\u{00e9}",
    ] {
        assert_eq!(
            IdUriV2::parse(bad),
            Err(IdUriV2Error::InvalidCharacter),
            "expected InvalidCharacter for {bad:?}"
        );
    }
}

#[test]
fn non_lowercase_id_scheme_or_missing_slashes_fail_as_invalid_scheme() {
    for bad in [
        "ID://node.example/a",
        "https://node.example/a",
        "id:/node.example/a",
        "id:node.example/a",
        "node.example/a",
    ] {
        assert_eq!(
            IdUriV2::parse(bad),
            Err(IdUriV2Error::InvalidScheme),
            "expected InvalidScheme for {bad:?}"
        );
    }
}
