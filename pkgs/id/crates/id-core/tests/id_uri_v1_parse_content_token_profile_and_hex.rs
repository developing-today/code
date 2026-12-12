#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_uri_parse::{UriParseError, parse};

#[test]
fn content_token_without_dot_fails_as_invalid_content_token() {
    assert_eq!(
        parse("id://local/ns/v1/content/raw-blake3-256"),
        Err(UriParseError::InvalidContentToken)
    );
}

#[test]
fn unsupported_hash_profile_is_rejected() {
    let hex64 = "0".repeat(64);
    for profile in ["atlas-chunk-sha256-utf8", "sha256", "RAW-BLAKE3-256"] {
        let uri = format!("id://local/ns/v1/content/{profile}.{hex64}");
        assert_eq!(parse(&uri), Err(UriParseError::UnsupportedHashProfile));
    }
}

#[test]
fn invalid_digest_length_or_uppercase_or_non_hex_fails() {
    for digest in [
        "0".repeat(63),
        "0".repeat(65),
        "A".repeat(64),
        "g".repeat(64),
    ] {
        let uri = format!("id://local/ns/v1/content/raw-blake3-256.{digest}");
        assert_eq!(
            parse(&uri),
            Err(UriParseError::InvalidDigestText),
            "expected InvalidDigestText for len={}",
            digest.len()
        );
    }
}
