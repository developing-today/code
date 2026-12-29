#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived test tables for `id_core::id_uri_parse` and `id_core::id_uri_format`:
//! canonical V1 `id://` URI parsing, formatting, round-trips, resolver-context
//! matching, and exhaustive `UriParseError` classification.
//!
//! Refs #20793, #20785.

use id_core::array_address::ArrayAddress;
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::id_uri_format::{format, format_array, format_content, resolve_context};
use id_core::id_uri_parse::{
    CONTENT_PROFILE, IdUriV1, MAX_ALIAS_LEN, SCHEME, UriParseError, UriTarget, VERSION, parse,
};

#[test]
fn v1_constants_are_pinned() {
    assert_eq!(SCHEME, "id");
    assert_eq!(VERSION, "v1");
    assert_eq!(CONTENT_PROFILE, "raw-blake3-256");
    assert_eq!(MAX_ALIAS_LEN, 63);
}

#[test]
fn array_uri_round_trip_table() {
    let cases: [(&str, &str, Vec<Option<Vec<u8>>>, &str); 4] = [
        ("local", "app", vec![], "id://local/app/v1/array"),
        (
            "r0.edge_1-a",
            "ns",
            vec![None, Some(b"hello-._~".to_vec())],
            "id://r0.edge_1-a/ns/v1/array/~/b.hello-._~",
        ),
        (
            "local",
            "ns/sub space",
            vec![Some(vec![0x2F, 0x20, 0x00, 0xFF]), Some(vec![])],
            "id://local/ns%2Fsub%20space/v1/array/b.%2F%20%00%FF/b.",
        ),
        (
            "local",
            "caf\u{00e9}",
            vec![None, None],
            "id://local/caf%C3%A9/v1/array/~/~",
        ),
    ];

    for (hint, namespace, slots, expected_uri) in cases {
        let addr = ArrayAddress::new(slots);
        let formatted = format_array(hint, namespace, &addr).unwrap();
        assert_eq!(formatted, expected_uri);

        let parsed = parse(&formatted).unwrap();
        assert_eq!(parsed.resolver_hint(), hint);
        assert_eq!(parsed.namespace(), namespace);
        assert_eq!(parsed.target(), &UriTarget::Array(addr.clone()));
        assert_eq!(format(&parsed), expected_uri);
        assert_eq!(parsed.to_string(), expected_uri);
        assert_eq!(IdUriV1::parse(&formatted).unwrap(), parsed);
    }

    let upper_scheme = parse("ID://local/app/v1/array").unwrap();
    assert_eq!(upper_scheme.format(), "id://local/app/v1/array");
}

#[test]
fn content_uri_round_trip_and_profile_rejection() {
    let cid = ContentId::of_bytes(HashProfile::RawBlake3_256, b"spec-table-payload").unwrap();
    let uri = format_content("local", "blobs", &cid).unwrap();
    assert!(uri.starts_with("id://local/blobs/v1/content/raw-blake3-256."));
    assert_eq!(
        uri.len(),
        "id://local/blobs/v1/content/raw-blake3-256.".len() + DIGEST_BYTES * 2
    );

    let parsed = parse(&uri).unwrap();
    assert_eq!(parsed.resolver_hint(), "local");
    assert_eq!(parsed.namespace(), "blobs");
    assert_eq!(parsed.target(), &UriTarget::Content(cid));
    assert_eq!(parsed.format(), uri);

    let atlas_cid = ContentId::of_bytes(HashProfile::AtlasChunkSha256Utf8, b"hello").unwrap();
    assert_eq!(
        format_content("local", "blobs", &atlas_cid),
        Err(UriParseError::UnsupportedHashProfile)
    );
}

#[test]
fn parse_error_classification_table() {
    let valid_hex = "0123456789abcdef".repeat(4);
    let upper_hex = "0123456789ABCDEF".repeat(4);
    let max_alias_ok = "a".repeat(MAX_ALIAS_LEN);
    let over_alias = "a".repeat(MAX_ALIAS_LEN + 1);

    assert!(parse(&format!("id://{max_alias_ok}/ns/v1/array")).is_ok());

    let cases: Vec<(String, UriParseError, &str)> = vec![
        (
            "id://local/ns/v1/array ".to_owned(),
            UriParseError::RawControlSpaceOrNonAscii,
            "raw_control_space_or_nonascii",
        ),
        (
            "id://local/ns/v1/array\n".to_owned(),
            UriParseError::RawControlSpaceOrNonAscii,
            "raw_control_space_or_nonascii",
        ),
        (
            "id://local/caf\u{00e9}/v1/array".to_owned(),
            UriParseError::RawControlSpaceOrNonAscii,
            "raw_control_space_or_nonascii",
        ),
        (
            "id://[::1]/ns/v1/array".to_owned(),
            UriParseError::UriParse,
            "uri_parse_error",
        ),
        (
            "http://local/ns/v1/array".to_owned(),
            UriParseError::InvalidSchemeOrMissingAuthority,
            "invalid_scheme_or_missing_authority",
        ),
        (
            "id:/ns/v1/array".to_owned(),
            UriParseError::InvalidSchemeOrMissingAuthority,
            "invalid_scheme_or_missing_authority",
        ),
        (
            "id:///ns/v1/array".to_owned(),
            UriParseError::InvalidSchemeOrMissingAuthority,
            "invalid_scheme_or_missing_authority",
        ),
        (
            "id://local/ns/v1/array?k=v".to_owned(),
            UriParseError::QueryOrFragmentNotInV1,
            "query_or_fragment_not_in_v1",
        ),
        (
            "id://local/ns/v1/array#frag".to_owned(),
            UriParseError::QueryOrFragmentNotInV1,
            "query_or_fragment_not_in_v1",
        ),
        (
            "id://Local/ns/v1/array".to_owned(),
            UriParseError::InvalidResolverAlias,
            "invalid_resolver_alias",
        ),
        (
            "id://-local/ns/v1/array".to_owned(),
            UriParseError::InvalidResolverAlias,
            "invalid_resolver_alias",
        ),
        (
            format!("id://{over_alias}/ns/v1/array"),
            UriParseError::InvalidResolverAlias,
            "invalid_resolver_alias",
        ),
        (
            "id://local".to_owned(),
            UriParseError::PathMustBeAbsolute,
            "path_must_be_absolute",
        ),
        (
            "id://local/ns/v1".to_owned(),
            UriParseError::EmptyOrMissingPathComponent,
            "empty_or_missing_path_component",
        ),
        (
            "id://local/ns/v1/array/".to_owned(),
            UriParseError::EmptyOrMissingPathComponent,
            "empty_or_missing_path_component",
        ),
        (
            "id://local//v1/array".to_owned(),
            UriParseError::EmptyOrMissingPathComponent,
            "empty_or_missing_path_component",
        ),
        (
            "id://local/ns%2/v1/array".to_owned(),
            UriParseError::MalformedPercentEscape,
            "malformed_percent_escape",
        ),
        (
            "id://local/ns@x/v1/array".to_owned(),
            UriParseError::RawNonUnreservedComponentByte,
            "raw_non_unreserved_component_byte",
        ),
        (
            "id://local/%FF/v1/array".to_owned(),
            UriParseError::InvalidNamespaceUtf8,
            "invalid_namespace_utf8",
        ),
        (
            "id://local/./v1/array".to_owned(),
            UriParseError::InvalidNamespaceComponent,
            "invalid_namespace_component",
        ),
        (
            "id://local/%2E%2E/v1/array".to_owned(),
            UriParseError::InvalidNamespaceComponent,
            "invalid_namespace_component",
        ),
        (
            "id://local/ns/v2/array".to_owned(),
            UriParseError::UnsupportedCriticalVersion,
            "unsupported_critical_version",
        ),
        (
            "id://local/ns/v1/blob".to_owned(),
            UriParseError::UnknownCriticalShape,
            "unknown_critical_shape",
        ),
        (
            format!("id://local/ns/v1/content/raw-blake3-256.{valid_hex}/extra"),
            UriParseError::UnknownCriticalShape,
            "unknown_critical_shape",
        ),
        (
            "id://local/ns/v1/array/badslot".to_owned(),
            UriParseError::InvalidArraySlotToken,
            "invalid_array_slot_token",
        ),
        (
            "id://local/ns/v1/array/b.%2f".to_owned(),
            UriParseError::NoncanonicalByteSlot,
            "noncanonical_byte_slot",
        ),
        (
            "id://local/ns/v1/array/b.%41".to_owned(),
            UriParseError::NoncanonicalByteSlot,
            "noncanonical_byte_slot",
        ),
        (
            "id://local/ns/v1/content/nodot".to_owned(),
            UriParseError::InvalidContentToken,
            "invalid_content_token",
        ),
        (
            format!("id://local/ns/v1/content/sha256.{valid_hex}"),
            UriParseError::UnsupportedHashProfile,
            "unsupported_hash_profile",
        ),
        (
            "id://local/ns/v1/content/raw-blake3-256.deadbeef".to_owned(),
            UriParseError::InvalidDigestText,
            "invalid_digest_text",
        ),
        (
            format!("id://local/ns/v1/content/raw-blake3-256.{upper_hex}"),
            UriParseError::InvalidDigestText,
            "invalid_digest_text",
        ),
    ];

    for (input, expected_err, expected_class) in cases {
        let err = parse(&input).unwrap_err();
        assert_eq!(err, expected_err, "input: {input}");
        assert_eq!(err.class(), expected_class);
        assert_eq!(err.to_string(), expected_class);
    }
}

#[test]
fn constructor_namespace_and_resolve_context_table() {
    let empty_addr = ArrayAddress::empty();
    assert_eq!(
        format_array("local", "", &empty_addr),
        Err(UriParseError::EmptyNamespace)
    );
    assert_eq!(UriParseError::EmptyNamespace.class(), "empty_namespace");
    assert_eq!(
        format_array("local", ".", &empty_addr),
        Err(UriParseError::DotSegmentNamespace)
    );
    assert_eq!(
        format_array("local", "..", &empty_addr),
        Err(UriParseError::DotSegmentNamespace)
    );
    assert_eq!(
        UriParseError::DotSegmentNamespace.class(),
        "dot_segment_namespace"
    );

    assert_eq!(resolve_context("local", "local"), Ok("local"));
    assert_eq!(
        resolve_context("hint-a", "hint-b"),
        Err(UriParseError::ResolverContextMismatch)
    );
    assert_eq!(
        UriParseError::ResolverContextMismatch.class(),
        "resolver_context_mismatch"
    );
    assert_eq!(
        resolve_context("BadHint", "local"),
        Err(UriParseError::InvalidResolverAlias)
    );
    assert_eq!(
        resolve_context("local", "BadLocal"),
        Err(UriParseError::InvalidResolverAlias)
    );
}
