//! Spec-derived test table: `id_uri` canonical normalization, fragment
//! stripping, round-trip idempotence, and `IdUriError` rejection matrix.
//!
//! Workstream: #20793 (Epic #20785; Refs #10980).
//! Source contract: `pkgs/id/crates/id-core/src/id_uri.rs:1-340`.
//!
//! Coverage statement:
//! - Covered: scheme/host/namespace lowercasing, unreserved percent-decoding,
//!   uppercase percent-hex normalization, path case preservation, trailing
//!   slash significance, `without_fragment()`, canonical round-trip
//!   idempotence, `text_segments()` invalid UTF-8 detection, `MAX_ID_URI_LEN`
//!   enforcement, and named `IdUriError` rejection classes (`NotIdScheme`,
//!   `UserinfoPresent`, `EmptyHost`, `BadPort`, `MissingNamespace`,
//!   `BadNamespace`, `MalformedPercentEncoding`, `InvalidCharacter`,
//!   `DotSegment`, `TooLong`).
//! - Not covered: server-side namespace registry dispatch (covered in
//!   `spec_table_id_namespace`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_uri::{Component, IdUri, IdUriError, MAX_ID_URI_LEN};

#[test]
fn spec_table_id_uri_canonical_normalization_and_round_trip() {
    let table: [(&str, &str, &str, &str, Option<&str>, Option<&str>); 5] = [
        (
            "doc_example_full",
            "ID://Example.NET/NOTE/Cal%65ndar/?view=card#week",
            "id://example.net/note/Calendar/?view=card#week",
            "note",
            Some("view=card"),
            Some("week"),
        ),
        (
            "explicit_port_and_uppercase_hex",
            "id://Host.Example:8443/App/a%2fb",
            "id://host.example:8443/app/a%2Fb",
            "app",
            None,
            None,
        ),
        (
            "root_namespace_only",
            "id://example.net/blob",
            "id://example.net/blob",
            "blob",
            None,
            None,
        ),
        (
            "trailing_slash_is_significant_empty_segment",
            "id://example.net/note/dir/",
            "id://example.net/note/dir/",
            "note",
            None,
            None,
        ),
        (
            "ipv4_host_preserved",
            "id://127.0.0.1:9000/ns-1/Item",
            "id://127.0.0.1:9000/ns-1/Item",
            "ns-1",
            None,
            None,
        ),
    ];

    for (label, input, expected_canonical, expected_ns, expected_q, expected_frag) in table {
        let uri = IdUri::parse(input).unwrap();
        assert_eq!(uri.to_string(), expected_canonical, "{label}: canonical");
        assert_eq!(uri.namespace(), expected_ns, "{label}: namespace");
        assert_eq!(uri.query(), expected_q, "{label}: query");
        assert_eq!(uri.fragment(), expected_frag, "{label}: fragment");

        // Canonical form round-trips to an equal IdUri.
        let reparsed = IdUri::parse(&uri.to_string()).unwrap();
        assert_eq!(reparsed, uri, "{label}: canonical round trip");

        // without_fragment strips only the fragment.
        let stripped = uri.without_fragment();
        assert_eq!(stripped.fragment(), None, "{label}: fragment stripped");
        assert_eq!(stripped.namespace(), uri.namespace(), "{label}: ns kept");
        assert_eq!(stripped.segments(), uri.segments(), "{label}: segs kept");
        assert_eq!(stripped.query(), uri.query(), "{label}: query kept");
    }

    // Trailing slash yields an explicit empty trailing segment.
    let trailing = IdUri::parse("id://example.net/note/dir/").unwrap();
    assert_eq!(trailing.segments(), &["dir".to_owned(), String::new()]);
}

#[test]
fn spec_table_id_uri_rejection_matrix() {
    assert_eq!(
        IdUri::parse("https://example.net/note/a").unwrap_err(),
        IdUriError::NotIdScheme
    );
    assert_eq!(
        IdUri::parse("id://user@example.net/note/a").unwrap_err(),
        IdUriError::UserinfoPresent
    );
    assert_eq!(
        IdUri::parse("id:///note/a").unwrap_err(),
        IdUriError::EmptyHost
    );
    assert!(matches!(
        IdUri::parse("id://example.net:99999/note/a").unwrap_err(),
        IdUriError::BadPort { .. }
    ));
    assert_eq!(
        IdUri::parse("id://example.net").unwrap_err(),
        IdUriError::MissingNamespace
    );
    assert!(matches!(
        IdUri::parse("id://example.net/1bad/a").unwrap_err(),
        IdUriError::BadNamespace { .. }
    ));
    assert!(matches!(
        IdUri::parse("id://example.net/note/bad%2").unwrap_err(),
        IdUriError::MalformedPercentEncoding {
            component: Component::Path,
            ..
        }
    ));
    assert!(matches!(
        IdUri::parse("id://example.net/note/has space").unwrap_err(),
        IdUriError::InvalidCharacter {
            component: Component::Path,
            ch: ' ',
        }
    ));

    for dot_url in [
        "id://example.net/note/.",
        "id://example.net/note/..",
        "id://example.net/note/%2E",
        "id://example.net/note/%2e%2e",
    ] {
        assert!(
            matches!(
                IdUri::parse(dot_url).unwrap_err(),
                IdUriError::DotSegment { .. }
            ),
            "{dot_url}: expected DotSegment"
        );
    }

    // Over MAX_ID_URI_LEN is rejected with TooLong, never truncated.
    let prefix = "id://example.net/note/";
    let oversized = format!("{prefix}{}", "a".repeat(MAX_ID_URI_LEN));
    assert!(matches!(
        IdUri::parse(&oversized).unwrap_err(),
        IdUriError::TooLong {
            max,
            ..
        } if max == MAX_ID_URI_LEN
    ));

    // Percent-encoded non-UTF-8 byte parses at URI layer, fails text_segments().
    let raw_bytes_uri = IdUri::parse("id://example.net/blob/%FF").unwrap();
    assert_eq!(raw_bytes_uri.segment_bytes(), vec![vec![0xff]]);
    assert_eq!(
        raw_bytes_uri.text_segments().unwrap_err(),
        IdUriError::InvalidUtf8 { index: 0 }
    );
}
