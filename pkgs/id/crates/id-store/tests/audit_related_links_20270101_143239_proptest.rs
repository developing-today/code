//! Property-based audit tests for [`id_store::related_links`]
//! (`Refs #11419`, `Refs #9114`, `Refs #9107`).
//!
//! Run slug: `id-store-audit-related-links-20270101-143239-v1`
//!
//! Strictly additive, file-disjoint integration tests covering:
//! - `PathRef` boundary length (`MAX_PATH_REF_BYTES` vs `+1`), syntax rejections,
//!   verbatim storage, and `PathComparison::Exact` vs `PathComparison::Nfc`
//! - `is_valid_relation` shape oracle and open-vocabulary preservation on read
//! - `LinkTarget` / `RelatedLink` canonical CBOR value round-trips and error classes
//! - `canonical_links` / `set_view_links` / `view_links` permutation invariance,
//!   deduplication, and empty-set removal
//! - `resolve_link` / `resolve_links` order-preserving `Resolved` vs `Dangling` classification

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeMap;

use id_core::canonical_cbor::{CborError, Value};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_store::related_links::{
    LINKS_VIEW_KEY, LinkError, LinkResolution, LinkTarget, MAX_PATH_REF_BYTES, PathComparison,
    PathRef, RelatedLink, canonical_links, is_valid_relation, resolve_link, resolve_links,
    set_view_links, view_links,
};
use proptest::prelude::*;

fn arb_segment() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,12}"
}

fn arb_path_ref() -> impl Strategy<Value = PathRef> {
    prop::collection::vec(arb_segment(), 1..=4)
        .prop_filter_map("valid PathRef", |segs| PathRef::new(&segs.join("/")).ok())
}

fn arb_target() -> impl Strategy<Value = LinkTarget> {
    prop_oneof![
        any::<[u8; 32]>()
            .prop_map(|digest| LinkTarget::ContentRef(ContentId::new(HashProfile::RawBlake3_256, digest))),
        any::<[u8; 32]>().prop_map(|digest| {
            let cid = ContentId::new(HashProfile::RawBlake3_256, digest);
            LinkTarget::SnapshotRef(EnvelopeId::from_content_id(cid))
        }),
        arb_path_ref().prop_map(LinkTarget::PathRef),
    ]
}

fn arb_relation() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-z][a-z0-9_-]{0,16}",
        "[A-Z0-9! ]{1,8}",
    ]
}

fn arb_link() -> impl Strategy<Value = RelatedLink> {
    (arb_relation(), arb_target()).prop_map(|(rel, target)| RelatedLink::new(rel, target))
}

#[test]
fn path_ref_length_cap_syntax_and_error_classes() {
    assert_eq!(LINKS_VIEW_KEY, "related_links");
    assert_eq!(MAX_PATH_REF_BYTES, 4096);

    let at_cap = "a".repeat(MAX_PATH_REF_BYTES);
    let ok_path = PathRef::new(&at_cap);
    assert!(ok_path.is_ok());
    if let Ok(p) = ok_path {
        assert_eq!(p.as_str(), at_cap);
        assert_eq!(format!("{p}"), at_cap);
    }

    let over_cap = "a".repeat(MAX_PATH_REF_BYTES + 1);
    let err = PathRef::new(&over_cap);
    assert!(matches!(
        err,
        Err(LinkError::ResourceLimit {
            limit: MAX_PATH_REF_BYTES,
            actual: 4097,
        })
    ));
    if let Err(e) = err {
        assert_eq!(e.class(), "resource_limit");
        assert!(format!("{e}").contains("4097"));
    }

    let invalid_inputs = [
        "",
        "/",
        "/leading",
        "trailing/",
        "double//slash",
        ".",
        "..",
        "a/./b",
        "a/../b",
        "./a",
        "../a",
    ];
    for raw in invalid_inputs {
        let res = PathRef::new(raw);
        assert!(matches!(res, Err(LinkError::InvalidPathRef { .. })));
        if let Err(e) = res {
            assert_eq!(e.class(), "invalid_path_ref");
        }
    }
}

#[test]
fn path_ref_preserves_unicode_spelling_and_compares_per_policy() {
    let composed_res = PathRef::new("notes/caf\u{00E9}.md");
    let decomposed_res = PathRef::new("notes/cafe\u{0301}.md");
    assert!(composed_res.is_ok());
    assert!(decomposed_res.is_ok());
    if let (Ok(composed), Ok(decomposed)) = (composed_res, decomposed_res) {
        assert_ne!(composed.as_str(), decomposed.as_str());
        assert!(!composed.same_target(&decomposed, PathComparison::Exact));
        assert!(composed.same_target(&decomposed, PathComparison::Nfc));
        assert_eq!(
            composed.comparison_key(PathComparison::Nfc),
            decomposed.comparison_key(PathComparison::Nfc)
        );
    }
}

#[test]
fn unsupported_target_kind_and_malformed_view_errors() {
    let external = Value::Map(vec![
        (
            Value::Text(String::from("kind")),
            Value::Text(String::from("external_url")),
        ),
        (
            Value::Text(String::from("url")),
            Value::Text(String::from("https://example.invalid")),
        ),
    ]);
    let res = LinkTarget::from_value(&external);
    assert!(matches!(
        res,
        Err(LinkError::UnsupportedTargetKind { ref kind }) if kind == "external_url"
    ));
    if let Err(e) = res {
        assert_eq!(e.class(), "unsupported_target_kind");
    }

    let unknown_field = Value::Map(vec![
        (
            Value::Text(String::from("extra")),
            Value::Text(String::from("nope")),
        ),
        (
            Value::Text(String::from("relation")),
            Value::Text(String::from("ref")),
        ),
        (
            Value::Text(String::from("target")),
            Value::Map(vec![
                (
                    Value::Text(String::from("kind")),
                    Value::Text(String::from("path")),
                ),
                (
                    Value::Text(String::from("path")),
                    Value::Text(String::from("a/b")),
                ),
            ]),
        ),
    ]);
    let extra_res = RelatedLink::from_value(&unknown_field);
    assert!(matches!(
        extra_res,
        Err(LinkError::Cbor(CborError::UnknownCriticalField { .. }))
    ));
    if let Err(e) = extra_res {
        assert_eq!(e.class(), "malformed");
    }

    let mut view = BTreeMap::new();
    view.insert(
        LINKS_VIEW_KEY.to_owned(),
        Value::Text(String::from("not-an-array")),
    );
    let view_err = view_links(&view);
    assert!(matches!(
        view_err,
        Err(LinkError::Field {
            field: "related_links",
            ..
        })
    ));
    if let Err(e) = view_err {
        assert_eq!(e.class(), "malformed");
    }
}

#[test]
fn is_valid_relation_matches_ascii_identifier_shape() {
    assert!(is_valid_relation("a"));
    assert!(is_valid_relation("see_also-2"));
    assert!(is_valid_relation("derived-from"));
    assert!(!is_valid_relation(""));
    assert!(!is_valid_relation("1bad"));
    assert!(!is_valid_relation("_lead"));
    assert!(!is_valid_relation("-lead"));
    assert!(!is_valid_relation("Upper"));
    assert!(!is_valid_relation("has space"));
    assert!(!is_valid_relation("caf\u{00E9}"));
}

proptest! {
    #[test]
    fn link_round_trips_and_preserves_open_vocabulary_relations(link in arb_link()) {
        let value = link.to_value();
        let decoded = RelatedLink::from_value(&value)
            .map_err(|err| TestCaseError::fail(format!("round-trip failed: {err}")))?;
        prop_assert_eq!(&decoded, &link);
        prop_assert_eq!(decoded.relation.as_str(), link.relation.as_str());

        let bytes_a = link.target.canonical_bytes()
            .map_err(|err| TestCaseError::fail(format!("canonical_bytes failed: {err}")))?;
        let bytes_b = decoded.target.canonical_bytes()
            .map_err(|err| TestCaseError::fail(format!("decoded canonical_bytes failed: {err}")))?;
        prop_assert_eq!(bytes_a, bytes_b);
    }

    #[test]
    fn canonical_links_and_view_storage_are_permutation_and_dup_invariant(
        links in prop::collection::vec(arb_link(), 0..=16),
    ) {
        let canon = canonical_links(&links)
            .map_err(|err| TestCaseError::fail(format!("canonical_links failed: {err}")))?;

        let mut rev_with_dups = links.clone();
        rev_with_dups.reverse();
        rev_with_dups.extend(links.iter().cloned());
        let canon_dup = canonical_links(&rev_with_dups)
            .map_err(|err| TestCaseError::fail(format!("canonical_links dup failed: {err}")))?;

        prop_assert_eq!(&canon, &canon_dup);

        // Pairwise strictly ascending by (relation, canonical target bytes).
        for pair in canon.windows(2) {
            if let [a, b] = pair {
                let bytes_a = a.target.canonical_bytes()
                    .map_err(|err| TestCaseError::fail(format!("bytes_a failed: {err}")))?;
                let bytes_b = b.target.canonical_bytes()
                    .map_err(|err| TestCaseError::fail(format!("bytes_b failed: {err}")))?;
                prop_assert!((&a.relation, &bytes_a) < (&b.relation, &bytes_b));
            }
        }

        let mut view = BTreeMap::new();
        set_view_links(&mut view, &links)
            .map_err(|err| TestCaseError::fail(format!("set_view_links failed: {err}")))?;
        if canon.is_empty() {
            prop_assert!(!view.contains_key(LINKS_VIEW_KEY));
        } else {
            prop_assert!(view.contains_key(LINKS_VIEW_KEY));
        }
        let read_back = view_links(&view)
            .map_err(|err| TestCaseError::fail(format!("view_links failed: {err}")))?;
        prop_assert_eq!(&read_back, &canon);

        // Clearing via empty slice removes the key completely.
        set_view_links(&mut view, &[])
            .map_err(|err| TestCaseError::fail(format!("clear set_view_links failed: {err}")))?;
        prop_assert!(!view.contains_key(LINKS_VIEW_KEY));
    }

    #[test]
    fn resolve_links_preserves_order_and_classifies_dangling(
        links in prop::collection::vec(arb_link(), 0..=16),
    ) {
        let predicate = |target: &LinkTarget| matches!(target, LinkTarget::PathRef(_));
        let results = resolve_links(&links, predicate);
        prop_assert_eq!(results.len(), links.len());
        for (link, res) in links.iter().zip(results.iter()) {
            let single = resolve_link(link, predicate);
            prop_assert_eq!(res, &single);
            prop_assert_eq!(res.target(), &link.target);
            if matches!(link.target, LinkTarget::PathRef(_)) {
                let is_resolved = matches!(res, LinkResolution::Resolved { .. });
                prop_assert!(is_resolved);
                prop_assert!(!res.is_dangling());
            } else {
                let is_dangling_variant = matches!(res, LinkResolution::Dangling { .. });
                prop_assert!(is_dangling_variant);
                prop_assert!(res.is_dangling());
            }
        }
    }
}
