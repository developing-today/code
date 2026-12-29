#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_uri_parse::{UriParseError, parse};

#[test]
fn missing_path_and_empty_or_short_segments_fail() {
    assert_eq!(parse("id://local"), Err(UriParseError::PathMustBeAbsolute));

    for bad in [
        "id://local/",
        "id://local/ns",
        "id://local/ns/v1",
        "id://local//v1/array",
        "id://local/ns/v1/array/",
        "id://local/ns/v1/array//~",
    ] {
        assert_eq!(
            parse(bad),
            Err(UriParseError::EmptyOrMissingPathComponent),
            "expected EmptyOrMissingPathComponent for {bad:?}"
        );
    }
}

#[test]
fn namespace_percent_encoding_utf8_and_dot_segments_are_validated() {
    assert_eq!(
        parse("id://local/bad%2/v1/array"),
        Err(UriParseError::MalformedPercentEscape)
    );
    assert_eq!(
        parse("id://local/a+b/v1/array"),
        Err(UriParseError::RawNonUnreservedComponentByte)
    );
    assert_eq!(
        parse("id://local/%FF/v1/array"),
        Err(UriParseError::InvalidNamespaceUtf8)
    );
    for dot in [".", "..", "%2E", "%2e%2e"] {
        let uri = format!("id://local/{dot}/v1/array");
        assert_eq!(parse(&uri), Err(UriParseError::InvalidNamespaceComponent));
    }
}
