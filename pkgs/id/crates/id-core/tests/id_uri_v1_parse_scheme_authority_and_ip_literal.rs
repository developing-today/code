#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_uri_parse::{UriParseError, parse};

#[test]
fn bracketed_ip_literal_authority_fails_as_uri_parse_error() {
    for bad in [
        "id://[::1]/ns/v1/array",
        "id://[fe80::1]/ns/v1/array",
    ] {
        assert_eq!(parse(bad), Err(UriParseError::UriParse));
    }
}

#[test]
fn wrong_scheme_or_missing_authority_fails() {
    for bad in [
        "https://local/ns/v1/array",
        "id:/ns/v1/array",
        "id:///ns/v1/array",
        "local/ns/v1/array",
        "://local/ns/v1/array",
    ] {
        assert_eq!(
            parse(bad),
            Err(UriParseError::InvalidSchemeOrMissingAuthority),
            "expected InvalidSchemeOrMissingAuthority for {bad:?}"
        );
    }
}
