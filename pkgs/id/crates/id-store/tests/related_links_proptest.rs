#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based tests for `id_store::related_links` path syntax, relation grammar,
//! canonical CBOR target round-trips, canonical ordering, and dangling-link resolution
//! (#11419, #9114, #4405).

use std::collections::BTreeMap;

use id_core::canonical_cbor::Value;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::{LocationRef, R2Locator, TypedLocator};
use id_core::namespace_definition::NamespaceId;
use id_core::signed_envelope::EnvelopeId;
use id_store::related_links::{
    LINKS_VIEW_KEY, LinkError, LinkTarget, MAX_PATH_REF_BYTES, PathComparison, PathRef,
    RelatedLink, canonical_links, is_valid_relation, resolve_links, set_view_links, view_links,
};
use proptest::prelude::*;

fn arb_segment() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,16}"
}

fn arb_valid_path_str() -> impl Strategy<Value = String> {
    prop::collection::vec(arb_segment(), 1..=5).prop_map(|segs| segs.join("/"))
}

fn arb_link_target() -> impl Strategy<Value = LinkTarget> {
    prop_oneof![
        prop::collection::vec(any::<u8>(), 1..=32).prop_map(|b| {
            LinkTarget::ContentRef(ContentId::of_bytes(HashProfile::RawBlake3_256, &b).unwrap())
        }),
        prop::collection::vec(any::<u8>(), 1..=32).prop_map(|b| {
            LinkTarget::SnapshotRef(EnvelopeId::from_content_id(
                ContentId::of_bytes(HashProfile::RawBlake3_256, &b).unwrap(),
            ))
        }),
        arb_valid_path_str().prop_map(|p| LinkTarget::PathRef(PathRef::new(&p).unwrap())),
        ("[a-z0-9]{1,8}", "[a-z0-9]{1,8}", arb_valid_path_str()).prop_map(|(acct, bkt, obj)| {
            let loc = TypedLocator::from(R2Locator::new(&acct, &bkt, &obj).unwrap());
            let ns = NamespaceId::new("ns-prop").unwrap();
            LinkTarget::LocationRef(LocationRef::new(loc, ns, "tenant/prop").unwrap())
        }),
    ]
}

fn arb_related_link() -> impl Strategy<Value = RelatedLink> {
    ("[a-z][a-z0-9_-]{0,16}", arb_link_target())
        .prop_map(|(rel, target)| RelatedLink::new(rel, target))
}

#[test]
fn path_ref_cap_and_unicode_comparison_modes() {
    let at_cap = "a".repeat(MAX_PATH_REF_BYTES);
    let ok = PathRef::new(&at_cap).unwrap();
    assert_eq!(ok.as_str().len(), MAX_PATH_REF_BYTES);

    let over_cap = "a".repeat(MAX_PATH_REF_BYTES + 1);
    let err = PathRef::new(&over_cap).unwrap_err();
    assert_eq!(err.class(), "resource_limit");
    assert!(matches!(
        err,
        LinkError::ResourceLimit {
            limit: MAX_PATH_REF_BYTES,
            actual,
        } if actual == MAX_PATH_REF_BYTES + 1
    ));

    let composed = PathRef::new("docs/caf\u{00e9}.txt").unwrap();
    let decomposed = PathRef::new("docs/cafe\u{0301}.txt").unwrap();
    assert!(!composed.same_target(&decomposed, PathComparison::Exact));
    assert!(composed.same_target(&decomposed, PathComparison::Nfc));
    assert_eq!(composed.as_str(), "docs/caf\u{00e9}.txt");
    assert_eq!(decomposed.as_str(), "docs/cafe\u{0301}.txt");
}

proptest! {
    #[test]
    fn path_ref_accepts_valid_relative_paths_and_rejects_invalid_segments(
        valid in arb_valid_path_str(),
        bad_kind in 0u8..6,
    ) {
        let p = PathRef::new(&valid).unwrap();
        prop_assert_eq!(p.as_str(), valid.as_str());
        prop_assert_eq!(p.to_string(), valid.clone());
        prop_assert!(p.same_target(&p, PathComparison::Exact));
        prop_assert!(p.same_target(&p, PathComparison::Nfc));

        let invalid = match bad_kind {
            0 => String::new(),
            1 => format!("/{valid}"),
            2 => format!("{valid}/"),
            3 => format!("{valid}//tail"),
            4 => format!("{valid}/./tail"),
            _ => format!("{valid}/../tail"),
        };
        let err = PathRef::new(&invalid).unwrap_err();
        prop_assert_eq!(err.class(), "invalid_path_ref");
        prop_assert!(matches!(err, LinkError::InvalidPathRef { .. }), "assertion failed");
    }

    #[test]
    fn is_valid_relation_matches_ascii_lowercase_identifier_spec(s in ".*") {
        let mut chars = s.chars();
        let expected = match chars.next() {
            Some(c) if c.is_ascii_lowercase() => {
                chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '-')
            }
            _ => false,
        };
        prop_assert_eq!(is_valid_relation(&s), expected);
    }

    #[test]
    fn related_link_cbor_value_round_trips_and_rejects_unknown_kind(
        link in arb_related_link(),
        bad_kind in "[a-z]{2,12}",
    ) {
        let val = link.to_value();
        let back = RelatedLink::from_value(&val).unwrap();
        prop_assert_eq!(&back, &link);

        let expected_kind = match &link.target {
            LinkTarget::ContentRef(_) => "content",
            LinkTarget::SnapshotRef(_) => "snapshot",
            LinkTarget::PathRef(_) => "path",
            LinkTarget::LocationRef(_) => "location",
        };
        prop_assert_eq!(link.target.kind(), expected_kind);

        prop_assume!(
            bad_kind != "content"
                && bad_kind != "snapshot"
                && bad_kind != "path"
                && bad_kind != "location"
        );
        let bad_target = Value::Map(vec![(
            Value::Text("kind".to_owned()),
            Value::Text(bad_kind.clone()),
        )]);
        let err = LinkTarget::from_value(&bad_target).unwrap_err();
        prop_assert_eq!(err.class(), "unsupported_target_kind");
        prop_assert_eq!(err, LinkError::UnsupportedTargetKind { kind: bad_kind });
    }

    #[test]
    fn canonical_links_and_view_links_are_permutation_idempotent(
        links in prop::collection::vec(arb_related_link(), 0..=8),
    ) {
        let c1 = canonical_links(&links).unwrap();
        let mut rev_dup = links.clone();
        rev_dup.reverse();
        rev_dup.extend(links);
        let c2 = canonical_links(&rev_dup).unwrap();
        prop_assert_eq!(&c1, &c2);
        prop_assert_eq!(&c1, &canonical_links(&c1).unwrap());

        let mut view = BTreeMap::new();
        set_view_links(&mut view, &rev_dup).unwrap();
        if c1.is_empty() {
            prop_assert!(!view.contains_key(LINKS_VIEW_KEY));
        } else {
            prop_assert!(view.contains_key(LINKS_VIEW_KEY));
        }
        prop_assert_eq!(view_links(&view).unwrap(), c1);

        // Clearing with empty slice removes LINKS_VIEW_KEY completely.
        set_view_links(&mut view, &[]).unwrap();
        prop_assert!(!view.contains_key(LINKS_VIEW_KEY));
        prop_assert!(view_links(&view).unwrap().is_empty());
    }

    #[test]
    fn resolve_links_preserves_order_and_partitions_dangling(
        links in prop::collection::vec(arb_related_link(), 0..=8),
    ) {
        let exists = |target: &LinkTarget| matches!(target, LinkTarget::PathRef(_));
        let results = resolve_links(&links, exists);
        prop_assert_eq!(results.len(), links.len());
        for (link, res) in links.iter().zip(results.iter()) {
            prop_assert_eq!(res.target(), &link.target);
            prop_assert_eq!(res.is_dangling(), !exists(&link.target));
        }
    }
}
