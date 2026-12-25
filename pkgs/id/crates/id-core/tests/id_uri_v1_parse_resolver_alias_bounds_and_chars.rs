#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_uri_parse::{MAX_ALIAS_LEN, UriParseError, parse};

#[test]
fn alias_at_63_bytes_succeeds_and_64_bytes_fails() {
    let ok_alias = format!("a{}", "0._-".repeat(15) + "bc");
    assert_eq!(ok_alias.len(), MAX_ALIAS_LEN);
    let ok_uri = format!("id://{ok_alias}/ns/v1/array");
    assert_eq!(parse(&ok_uri).unwrap().resolver_hint(), ok_alias);

    let too_long = "a".repeat(MAX_ALIAS_LEN + 1);
    let bad_uri = format!("id://{too_long}/ns/v1/array");
    assert_eq!(parse(&bad_uri), Err(UriParseError::InvalidResolverAlias));
}

#[test]
fn invalid_alias_characters_and_leading_punctuation_fail() {
    for bad_alias in ["Local", "-a", ".a", "_a", "a:80", "user@host", "a~b"] {
        let uri = format!("id://{bad_alias}/ns/v1/array");
        assert_eq!(
            parse(&uri),
            Err(UriParseError::InvalidResolverAlias),
            "expected InvalidResolverAlias for {bad_alias:?}"
        );
    }
}
