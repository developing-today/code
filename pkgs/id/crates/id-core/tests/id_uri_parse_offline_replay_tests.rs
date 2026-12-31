//! Defensive offline-replay verification tests for `id_core::id_uri_parse`
//! (Refs #10260, #10273).
//!
//! Exercises visible-ASCII/query/fragment/bracket rejection, resolver alias
//! length and character boundaries, path segmentation and dot-segment/UTF-8
//! rejection, canonical `b.<pct-octets>` slot enforcement, strict
//! `raw-blake3-256` lowercase-hex content tokens, single-decode `%2F`/`%252F`
//! namespace handling and non-canonical namespace/scheme normalization,
//! `IdUriV1::new` validation, and `UriParseError::class` contract stability.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::error::Error;

use id_core::array_address::ArrayAddress;
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::id_uri_parse::{
    CONTENT_PROFILE, IdUriV1, MAX_ALIAS_LEN, SCHEME, UriParseError, UriTarget, VERSION, parse,
};

#[test]
fn offline_replay_ascii_visibility_query_fragment_and_bracket_authority_rejected() {
    for raw in [
        "id://r/ns/v1/array ",
        "id://r/ns/v1/array\t",
        "id://r/ns/v1/array\0",
        "id://r/ns/v1/array\x7f",
        "id://r/caf\u{00E9}/v1/array",
    ] {
        assert_eq!(parse(raw), Err(UriParseError::RawControlSpaceOrNonAscii));
    }

    for qf in [
        "id://r/ns/v1/array?",
        "id://r/ns/v1/array?k=v",
        "id://r/ns/v1/array#",
        "id://r/ns/v1/array#frag",
        "id://r?q/ns/v1/array",
    ] {
        assert_eq!(parse(qf), Err(UriParseError::QueryOrFragmentNotInV1));
    }

    assert_eq!(
        parse("id://[::1]/ns/v1/array"),
        Err(UriParseError::UriParse)
    );

    for bad_scheme in [
        "https://r/ns/v1/array",
        "id:///ns/v1/array",
        "id:ns/v1/array",
        "//r/ns/v1/array",
        "not-a-uri",
    ] {
        assert_eq!(
            parse(bad_scheme),
            Err(UriParseError::InvalidSchemeOrMissingAuthority)
        );
    }
}

#[test]
fn offline_replay_resolver_alias_boundaries_and_max_len_63() {
    let max_alias = format!("a{}", "b0._-".repeat(12) + "cd");
    assert_eq!(max_alias.len(), MAX_ALIAS_LEN);
    let parsed_max = parse(&format!("{SCHEME}://{max_alias}/ns/{VERSION}/array"))
        .expect("63-byte alias accepted");
    assert_eq!(parsed_max.resolver_hint(), max_alias);

    let single_digit = parse("id://0/ns/v1/array").expect("single-digit alias accepted");
    assert_eq!(single_digit.resolver_hint(), "0");

    let too_long = "a".repeat(MAX_ALIAS_LEN + 1);
    for bad_alias in [
        too_long.as_str(),
        "Upper",
        ".leading-dot",
        "_leading-underscore",
        "-leading-dash",
        "user@host",
        "host:8080",
    ] {
        assert_eq!(
            parse(&format!("id://{bad_alias}/ns/v1/array")),
            Err(UriParseError::InvalidResolverAlias),
            "alias={bad_alias}"
        );
    }
}

#[test]
fn offline_replay_path_structure_dot_segments_utf8_and_critical_version_shape() {
    assert_eq!(parse("id://r"), Err(UriParseError::PathMustBeAbsolute));

    for bad_path in [
        "id://r/",
        "id://r/ns/v1",
        "id://r/ns//v1/array",
        "id://r/ns/v1/array/",
        "id://r//v1/array",
    ] {
        assert_eq!(
            parse(bad_path),
            Err(UriParseError::EmptyOrMissingPathComponent),
            "path={bad_path}"
        );
    }

    for dot_ns in [
        "id://r/./v1/array",
        "id://r/../v1/array",
        "id://r/%2E/v1/array",
        "id://r/%2E%2E/v1/array",
    ] {
        assert_eq!(
            parse(dot_ns),
            Err(UriParseError::InvalidNamespaceComponent),
            "dot_ns={dot_ns}"
        );
    }

    assert_eq!(
        parse("id://r/%FF%FE/v1/array"),
        Err(UriParseError::InvalidNamespaceUtf8)
    );
    assert_eq!(
        parse("id://r/bad%2/v1/array"),
        Err(UriParseError::MalformedPercentEscape)
    );
    assert_eq!(
        parse("id://r/bad%ZZ/v1/array"),
        Err(UriParseError::MalformedPercentEscape)
    );
    assert_eq!(
        parse("id://r/a:b/v1/array"),
        Err(UriParseError::RawNonUnreservedComponentByte)
    );

    assert_eq!(
        parse("id://r/ns/v2/array"),
        Err(UriParseError::UnsupportedCriticalVersion)
    );
    for bad_shape in [
        "id://r/ns/v1/blob",
        "id://r/ns/v1/content",
        "id://r/ns/v1/content/a/b",
    ] {
        assert_eq!(
            parse(bad_shape),
            Err(UriParseError::UnknownCriticalShape),
            "shape={bad_shape}"
        );
    }
}

#[test]
fn offline_replay_array_slot_canonical_encoding_and_null_vs_empty_bytes() {
    let empty_arr = parse("id://r/ns/v1/array").expect("empty array");
    assert_eq!(
        empty_arr.target(),
        &UriTarget::Array(ArrayAddress::new(Vec::new()))
    );
    assert_eq!(empty_arr.format(), "id://r/ns/v1/array");

    let canonical = "id://r/ns/v1/array/~/b./b.abc-._~/b.%00%2F%FF";
    let parsed = parse(canonical).expect("canonical array");
    assert_eq!(
        parsed.target(),
        &UriTarget::Array(ArrayAddress::new(vec![
            None,
            Some(Vec::new()),
            Some(b"abc-._~".to_vec()),
            Some(vec![0x00, b'/', 0xFF]),
        ]))
    );
    assert_eq!(parsed.format(), canonical);
    assert_eq!(IdUriV1::parse(&parsed.format()), Ok(parsed));

    assert_eq!(
        parse("id://r/ns/v1/array/x.abc"),
        Err(UriParseError::InvalidArraySlotToken)
    );
    assert_eq!(
        parse("id://r/ns/v1/array/b"),
        Err(UriParseError::InvalidArraySlotToken)
    );
    // Lowercase percent escape and over-encoded unreserved ASCII fail canonical check.
    assert_eq!(
        parse("id://r/ns/v1/array/b.%2f"),
        Err(UriParseError::NoncanonicalByteSlot)
    );
    assert_eq!(
        parse("id://r/ns/v1/array/b.%61"),
        Err(UriParseError::NoncanonicalByteSlot)
    );
    assert_eq!(
        parse("id://r/ns/v1/array/b.a:b"),
        Err(UriParseError::RawNonUnreservedComponentByte)
    );
}

#[test]
fn offline_replay_content_id_profile_and_lowercase_64_hex_strictness() {
    let digest_hex = "0123456789abcdef".repeat(4);
    let uri_text = format!("id://r/ns/v1/content/{CONTENT_PROFILE}.{digest_hex}");
    let parsed = parse(&uri_text).expect("valid content uri");

    let mut expected_digest = [0_u8; DIGEST_BYTES];
    let pattern = [0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef];
    for chunk in expected_digest.chunks_exact_mut(8) {
        chunk.copy_from_slice(&pattern);
    }
    assert_eq!(
        parsed.target(),
        &UriTarget::Content(ContentId::new(HashProfile::RawBlake3_256, expected_digest))
    );
    assert_eq!(parsed.format(), uri_text);

    assert_eq!(
        parse("id://r/ns/v1/content/nodot"),
        Err(UriParseError::InvalidContentToken)
    );
    assert_eq!(
        parse(&format!("id://r/ns/v1/content/sha256.{digest_hex}")),
        Err(UriParseError::UnsupportedHashProfile)
    );
    for bad_digest in [
        "0".repeat(63),
        "0".repeat(65),
        "A".repeat(64),
        format!("{}g", "0".repeat(63)),
    ] {
        assert_eq!(
            parse(&format!(
                "id://r/ns/v1/content/{CONTENT_PROFILE}.{bad_digest}"
            )),
            Err(UriParseError::InvalidDigestText),
            "digest={bad_digest}"
        );
    }
}

#[test]
fn offline_replay_percent_2f_in_namespace_is_data_not_separator_and_documents_noncanonical_ns() {
    // %2F stays inside the namespace segment and %252F is never double-decoded.
    let slash_ns = parse("id://r/a%2Fb/v1/array").expect("escaped slash in namespace");
    assert_eq!(slash_ns.namespace(), "a/b");
    assert_eq!(slash_ns.format(), "id://r/a%2Fb/v1/array");

    let literal_pct = parse("id://r/a%252Fb/v1/array").expect("single decode only");
    assert_eq!(literal_pct.namespace(), "a%2Fb");
    assert_eq!(literal_pct.format(), "id://r/a%252Fb/v1/array");

    // Documents current parser behavior: unlike b.<pct-octets> slots, namespace
    // decoding accepts lowercase %2f, over-encoded unreserved bytes (%61), and
    // uppercase scheme (ID://), all normalizing to the same canonical format().
    for variant in [
        "id://r/a%2fb/v1/array",
        "id://r/%61%2Fb/v1/array",
        "ID://r/a%2Fb/v1/array",
    ] {
        let parsed = parse(variant).expect("accepted non-canonical variant");
        assert_eq!(parsed, slash_ns);
        assert_eq!(parsed.format(), "id://r/a%2Fb/v1/array");
    }
}

#[test]
fn offline_replay_id_uri_v1_constructor_validation_and_display_equivalence() {
    let uri = IdUriV1::new(
        "resolver_1",
        "team/alpha",
        UriTarget::Array(ArrayAddress::new(vec![None, Some(b"ok".to_vec())])),
    )
    .expect("valid IdUriV1");
    assert_eq!(uri.resolver_hint(), "resolver_1");
    assert_eq!(uri.namespace(), "team/alpha");
    assert_eq!(format!("{uri}"), uri.format());
    assert_eq!(uri.format(), "id://resolver_1/team%2Falpha/v1/array/~/b.ok");

    assert_eq!(
        IdUriV1::new(
            "BadAlias",
            "ns",
            UriTarget::Array(ArrayAddress::new(Vec::new()))
        ),
        Err(UriParseError::InvalidResolverAlias)
    );
    assert_eq!(
        IdUriV1::new("r", "", UriTarget::Array(ArrayAddress::new(Vec::new()))),
        Err(UriParseError::EmptyNamespace)
    );
    for dot in [".", ".."] {
        assert_eq!(
            IdUriV1::new("r", dot, UriTarget::Array(ArrayAddress::new(Vec::new()))),
            Err(UriParseError::DotSegmentNamespace)
        );
    }
}

#[test]
fn offline_replay_error_class_names_and_display_match_reference_contract() {
    for (err, expected) in [
        (
            UriParseError::RawControlSpaceOrNonAscii,
            "raw_control_space_or_nonascii",
        ),
        (UriParseError::UriParse, "uri_parse_error"),
        (
            UriParseError::InvalidSchemeOrMissingAuthority,
            "invalid_scheme_or_missing_authority",
        ),
        (
            UriParseError::QueryOrFragmentNotInV1,
            "query_or_fragment_not_in_v1",
        ),
        (
            UriParseError::InvalidResolverAlias,
            "invalid_resolver_alias",
        ),
        (UriParseError::PathMustBeAbsolute, "path_must_be_absolute"),
        (
            UriParseError::EmptyOrMissingPathComponent,
            "empty_or_missing_path_component",
        ),
        (
            UriParseError::MalformedPercentEscape,
            "malformed_percent_escape",
        ),
        (
            UriParseError::RawNonUnreservedComponentByte,
            "raw_non_unreserved_component_byte",
        ),
        (
            UriParseError::InvalidNamespaceUtf8,
            "invalid_namespace_utf8",
        ),
        (
            UriParseError::InvalidNamespaceComponent,
            "invalid_namespace_component",
        ),
        (
            UriParseError::UnsupportedCriticalVersion,
            "unsupported_critical_version",
        ),
        (
            UriParseError::UnknownCriticalShape,
            "unknown_critical_shape",
        ),
        (
            UriParseError::InvalidArraySlotToken,
            "invalid_array_slot_token",
        ),
        (
            UriParseError::NoncanonicalByteSlot,
            "noncanonical_byte_slot",
        ),
        (UriParseError::InvalidContentToken, "invalid_content_token"),
        (
            UriParseError::UnsupportedHashProfile,
            "unsupported_hash_profile",
        ),
        (UriParseError::InvalidDigestText, "invalid_digest_text"),
        (UriParseError::EmptyNamespace, "empty_namespace"),
        (UriParseError::DotSegmentNamespace, "dot_segment_namespace"),
        (
            UriParseError::ResolverContextMismatch,
            "resolver_context_mismatch",
        ),
    ] {
        assert_eq!(err.class(), expected);
        assert_eq!(format!("{err}"), expected);
        let dyn_err: &dyn Error = &err;
        assert!(dyn_err.source().is_none());
    }
}
