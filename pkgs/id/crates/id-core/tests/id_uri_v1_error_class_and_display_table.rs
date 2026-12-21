#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::error::Error;

use id_core::id_uri_parse::UriParseError;

#[test]
fn all_uri_parse_error_variants_have_stable_class_names_matching_display() {
    let cases = [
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
    ];

    for (err, expected) in cases {
        assert_eq!(err.class(), expected);
        assert_eq!(err.to_string(), expected);
        let dyn_err: &dyn Error = &err;
        assert!(dyn_err.source().is_none());
    }
}
