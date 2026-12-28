//! Spec-derived test table: `id_namespace` declaration validation,
//! server-scoped `id://` selection, Text/B64/Extension path decoding,
//! declared query parameter enforcement, and `ResolveError` matrix.
//!
//! Workstream: #20793 (Epic #20785; Refs #10981).
//! Source contract: `pkgs/id/crates/id-core/src/id_namespace.rs:1-620`.
//!
//! Coverage statement:
//! - Covered: `NamespaceDeclaration::new` name grammar and lowercasing,
//!   `MAX_ID_URI_LEN` ceiling enforcement, duplicate namespace refusal,
//!   `NamespaceRegistry::select` for case-sensitive and case-insensitive
//!   `Encoding::Text` and `Encoding::B64`, `ResolveError` variants
//!   (`WrongServer`, `UnknownNamespace`, `UndeclaredQueryParameter`,
//!   `TooLong`, `BadSegment`, `UnsupportedEncoding`), and
//!   `select_with_extension_decoder`.
//! - Not covered: handler-specific write/resolve authorization enforcement.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::id_namespace::{
    Access, CoreType, DeclarationError, Encoding, HandlerId, NamespaceDeclaration, NamespacePath,
    NamespaceRegistry, NamespaceRules, ResolveError, ServerAuthority,
};
use id_core::id_uri::{IdUri, MAX_ID_URI_LEN};

fn build_registry() -> NamespaceRegistry {
    let server = ServerAuthority::parse("example.net").unwrap();
    let mut reg = NamespaceRegistry::new(server);

    let mut note_rules = NamespaceRules::default();
    note_rules.query_params = BTreeSet::from(["view".to_owned()]);
    reg.declare(
        NamespaceDeclaration::new(
            "Note",
            CoreType::Hierarchical,
            HandlerId("note-handler".to_owned()),
            Encoding::Text,
            note_rules,
        )
        .unwrap(),
    )
    .unwrap();

    let mut ci_rules = NamespaceRules::default();
    ci_rules.case_sensitive_paths = false;
    reg.declare(
        NamespaceDeclaration::new(
            "ci",
            CoreType::Hierarchical,
            HandlerId("ci-handler".to_owned()),
            Encoding::Text,
            ci_rules,
        )
        .unwrap(),
    )
    .unwrap();

    reg.declare(
        NamespaceDeclaration::new(
            "blob",
            CoreType::Hash,
            HandlerId("blob-handler".to_owned()),
            Encoding::B64,
            NamespaceRules::default(),
        )
        .unwrap(),
    )
    .unwrap();

    let mut short_rules = NamespaceRules::default();
    short_rules.max_url_len = Some(32);
    reg.declare(
        NamespaceDeclaration::new(
            "short",
            CoreType::ArrayAddress,
            HandlerId("short-handler".to_owned()),
            Encoding::Text,
            short_rules,
        )
        .unwrap(),
    )
    .unwrap();

    reg.declare(
        NamespaceDeclaration::new(
            "ext",
            CoreType::Extension("custom-core".to_owned()),
            HandlerId("ext-handler".to_owned()),
            Encoding::Extension("custom-v1".to_owned()),
            NamespaceRules::default(),
        )
        .unwrap(),
    )
    .unwrap();

    reg
}

#[test]
fn spec_table_namespace_declaration_grammar_and_limits() {
    for (input, expected) in [("note", "note"), ("My-App2", "my-app2"), ("a", "a")] {
        let decl = NamespaceDeclaration::new(
            input,
            CoreType::Hierarchical,
            HandlerId("h".to_owned()),
            Encoding::Text,
            NamespaceRules::default(),
        )
        .unwrap();
        assert_eq!(decl.name(), expected);
        assert!(decl.rules().resolve.is_anyone());
        assert!(decl.rules().write.is_nobody());
        assert!(!Access::Policy("members".to_owned()).is_anyone());
    }

    for bad in ["", "1abc", "-abc", "a_b", "a.b"] {
        let err = NamespaceDeclaration::new(
            bad,
            CoreType::Hierarchical,
            HandlerId("h".to_owned()),
            Encoding::Text,
            NamespaceRules::default(),
        )
        .unwrap_err();
        assert_eq!(err, DeclarationError::BadName(bad.to_owned()));
    }

    let mut too_high = NamespaceRules::default();
    too_high.max_url_len = Some(MAX_ID_URI_LEN + 1);
    let err = NamespaceDeclaration::new(
        "ok",
        CoreType::Hierarchical,
        HandlerId("h".to_owned()),
        Encoding::Text,
        too_high,
    )
    .unwrap_err();
    assert_eq!(
        err,
        DeclarationError::LimitTooHigh {
            limit: MAX_ID_URI_LEN + 1,
            max: MAX_ID_URI_LEN,
        }
    );

    // Duplicate registration on the same server fails.
    let mut reg = build_registry();
    let dup = NamespaceDeclaration::new(
        "note",
        CoreType::Hierarchical,
        HandlerId("other".to_owned()),
        Encoding::Text,
        NamespaceRules::default(),
    )
    .unwrap();
    assert_eq!(
        reg.declare(dup).unwrap_err(),
        DeclarationError::Duplicate("note".to_owned())
    );
}

#[test]
fn spec_table_namespace_selection_encodings_and_queries() {
    let reg = build_registry();

    // Case-sensitive Text with declared query parameter.
    let uri = IdUri::parse("id://example.net/note/Alpha/Beta?view=card").unwrap();
    let sel = reg.select(&uri).unwrap();
    assert_eq!(sel.handler, &HandlerId("note-handler".to_owned()));
    assert_eq!(
        sel.path,
        NamespacePath::Text(vec!["Alpha".to_owned(), "Beta".to_owned()])
    );
    assert!(sel.path.is_text());
    assert_eq!(sel.path.segment_count(), 2);
    assert_eq!(sel.query, vec![("view".to_owned(), "card".to_owned())]);

    // Case-insensitive Text lowercases segments.
    let ci_uri = IdUri::parse("id://example.net/ci/Alpha/Beta").unwrap();
    let ci_sel = reg.select(&ci_uri).unwrap();
    assert_eq!(
        ci_sel.path,
        NamespacePath::Text(vec!["alpha".to_owned(), "beta".to_owned()])
    );

    // B64 decodes unpadded URL-safe base64 segments to bytes ("hello" -> "aGVsbG8").
    let b64_uri = IdUri::parse("id://example.net/blob/aGVsbG8").unwrap();
    let b64_sel = reg.select(&b64_uri).unwrap();
    assert_eq!(b64_sel.path, NamespacePath::Bytes(vec![b"hello".to_vec()]));
    assert!(b64_sel.path.is_bytes());
    assert_eq!(b64_sel.path.segment_count(), 1);
}

#[test]
fn spec_table_namespace_resolution_error_matrix_and_extension_decoder() {
    let reg = build_registry();

    // Wrong server.
    let wrong = IdUri::parse("id://other.net/note/a").unwrap();
    assert!(matches!(
        reg.select(&wrong).unwrap_err(),
        ResolveError::WrongServer { .. }
    ));

    // Unknown namespace.
    let unknown = IdUri::parse("id://example.net/missing/a").unwrap();
    assert!(matches!(
        reg.select(&unknown).unwrap_err(),
        ResolveError::UnknownNamespace { ref namespace, .. } if namespace == "missing"
    ));

    // Undeclared query parameter.
    let bad_q = IdUri::parse("id://example.net/note/a?bogus=1").unwrap();
    assert!(matches!(
        reg.select(&bad_q).unwrap_err(),
        ResolveError::UndeclaredQueryParameter { ref param, .. } if param == "bogus"
    ));

    // Namespace-specific URL length cap.
    let long = IdUri::parse("id://example.net/short/this-path-is-over-32-bytes").unwrap();
    assert!(matches!(
        reg.select(&long).unwrap_err(),
        ResolveError::TooLong { max: 32, .. }
    ));

    // Invalid base64url segment (length 1 mod 4 is always invalid).
    let bad_b64 = IdUri::parse("id://example.net/blob/a").unwrap();
    assert_eq!(
        reg.select(&bad_b64).unwrap_err(),
        ResolveError::BadSegment {
            index: 0,
            encoding: Encoding::B64,
        }
    );

    // Extension encoding fails under select(), succeeds with custom decoder.
    let ext_uri = IdUri::parse("id://example.net/ext/raw").unwrap();
    assert!(matches!(
        reg.select(&ext_uri).unwrap_err(),
        ResolveError::UnsupportedEncoding {
            ref encoding,
            ..
        } if encoding.is_extension()
    ));
    let ext_sel = reg
        .select_with_extension_decoder(&ext_uri, |enc, segs| {
            if enc == "custom-v1" {
                Some(NamespacePath::Bytes(segs.to_vec()))
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(ext_sel.path, NamespacePath::Bytes(vec![b"raw".to_vec()]));
}
