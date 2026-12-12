#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_uri_parse::{UriParseError, parse};

#[test]
fn non_v1_versions_fail_as_unsupported_critical_version() {
    for ver in ["v0", "v2", "V1", "1"] {
        let uri = format!("id://local/ns/{ver}/array");
        assert_eq!(
            parse(&uri),
            Err(UriParseError::UnsupportedCriticalVersion),
            "expected UnsupportedCriticalVersion for {ver:?}"
        );
    }
}

#[test]
fn unknown_shapes_and_wrong_content_arity_fail_as_unknown_critical_shape() {
    let zero_hex = "0".repeat(64);
    for bad in [
        "id://local/ns/v1/derived/abc".to_owned(),
        "id://local/ns/v1/ARRAY".to_owned(),
        "id://local/ns/v1/content".to_owned(),
        format!("id://local/ns/v1/content/raw-blake3-256.{zero_hex}/extra"),
    ] {
        assert_eq!(
            parse(&bad),
            Err(UriParseError::UnknownCriticalShape),
            "expected UnknownCriticalShape for {bad:?}"
        );
    }
}
