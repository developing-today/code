#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_uri_parse::{UriParseError, parse};

#[test]
fn control_space_and_non_ascii_bytes_fail_before_other_checks() {
    for bad in [
        "id://local/ns/v1/array ",
        " id://local/ns/v1/array",
        "id://local/ns/v1/array\n",
        "id://local/ns/v1/array\x00",
        "id://local/ns/v1/array/b.caf\u{00e9}",
    ] {
        assert_eq!(parse(bad), Err(UriParseError::RawControlSpaceOrNonAscii));
    }
}

#[test]
fn query_and_fragment_delimiters_are_forbidden_in_v1() {
    for bad in [
        "id://local/ns/v1/array?",
        "id://local/ns/v1/array?k=v",
        "id://local/ns/v1/array#",
        "id://local/ns/v1/array#frag",
    ] {
        assert_eq!(parse(bad), Err(UriParseError::QueryOrFragmentNotInV1));
    }
}
