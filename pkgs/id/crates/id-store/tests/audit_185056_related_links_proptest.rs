#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit suite for `id_store::related_links`.
//!
//! Verifies `PathRef` syntax validation, byte-length cap, Exact vs. NFC
//! comparison, `LinkTarget` / `RelatedLink` canonical CBOR round-trips and
//! unknown-kind rejection, permutation-invariant deduplicating
//! `canonical_links` / `set_view_links`, and dangling-preserving `resolve_links`.

use std::collections::BTreeMap;

use id_core::canonical_cbor::Value;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_store::related_links::{
    LINKS_VIEW_KEY, LinkError, LinkResolution, LinkTarget, MAX_PATH_REF_BYTES, PathComparison,
    PathRef, RelatedLink, canonical_links, is_valid_relation, resolve_link, resolve_links,
    set_view_links, view_links,
};
use proptest::prelude::*;

fn arb_seg() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,16}"
}

fn arb_rel() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,14}"
}

fn arb_target() -> impl Strategy<Value = LinkTarget> {
    prop_oneof![
        prop::array::uniform32(any::<u8>())
            .prop_map(|d| LinkTarget::ContentRef(ContentId::new(HashProfile::RawBlake3_256, d))),
        prop::array::uniform32(any::<u8>()).prop_map(|d| {
            LinkTarget::SnapshotRef(EnvelopeId::from_content_id(ContentId::new(
                HashProfile::RawBlake3_256,
                d,
            )))
        }),
        prop::collection::vec(arb_seg(), 1..=4)
            .prop_map(|segs| LinkTarget::PathRef(PathRef::new(&segs.join("/")).unwrap())),
    ]
}

fn arb_link() -> impl Strategy<Value = RelatedLink> {
    (arb_rel(), arb_target()).prop_map(|(r, t)| RelatedLink::new(r, t))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn path_ref_validates_syntax_cap_and_comparison_policies(
        segs in prop::collection::vec(arb_seg(), 1..=5),
        extra in 1usize..=64usize,
    ) {
        let joined = segs.join("/");
        let path = PathRef::new(&joined).unwrap();
        prop_assert_eq!(path.as_str(), joined.as_str());
        prop_assert!(path.same_target(&path, PathComparison::Exact));
        prop_assert!(path.same_target(&path, PathComparison::Nfc));

        // Leading slash, empty segment, '.', and '..' are rejected.
        let leading = format!("/{joined}");
        let err_lead = PathRef::new(&leading).unwrap_err();
        prop_assert!(matches!(err_lead, LinkError::InvalidPathRef { .. }), "expected LinkError::InvalidPathRef");
        prop_assert_eq!(err_lead.class(), "invalid_path_ref");

        for bad in ["", "a//b", "./a", "a/./b", "../a", "a/../b"] {
            prop_assert!(matches!(
                PathRef::new(bad),
                Err(LinkError::InvalidPathRef { .. })
            ), "expected LinkError::InvalidPathRef");
        }

        // Over MAX_PATH_REF_BYTES fails with ResourceLimit.
        let oversize = "a".repeat(MAX_PATH_REF_BYTES + extra);
        let err_cap = PathRef::new(&oversize).unwrap_err();
        prop_assert!(matches!(
            err_cap,
            LinkError::ResourceLimit {
                limit: MAX_PATH_REF_BYTES,
                ..
            }
        ), "expected LinkError::ResourceLimit");
        prop_assert_eq!(err_cap.class(), "resource_limit");

        // Exact vs NFC distinction on composed vs decomposed e-acute.
        let composed = PathRef::new("caf\u{00E9}").unwrap();
        let decomposed = PathRef::new("cafe\u{0301}").unwrap();
        prop_assert!(!composed.same_target(&decomposed, PathComparison::Exact));
        prop_assert!(composed.same_target(&decomposed, PathComparison::Nfc));
    }

    #[test]
    fn link_target_and_related_link_cbor_roundtrip_and_reject_unknown_kind(
        link in arb_link(),
        bad_kind in "[a-z]{5,12}",
    ) {
        prop_assume!(!matches!(
            bad_kind.as_str(),
            "content" | "snapshot" | "path" | "location"
        ));
        prop_assert!(is_valid_relation(&link.relation));

        let val = link.to_value();
        prop_assert_eq!(RelatedLink::from_value(&val), Ok(link.clone()));
        prop_assert_eq!(
            LinkTarget::from_value(&link.target.to_value()),
            Ok(link.target)
        );

        let unknown_val = Value::Map(vec![(
            Value::Text("kind".to_owned()),
            Value::Text(bad_kind.clone()),
        )]);
        let err = LinkTarget::from_value(&unknown_val).unwrap_err();
        prop_assert_eq!(err.clone(), LinkError::UnsupportedTargetKind { kind: bad_kind });
        prop_assert_eq!(err.class(), "unsupported_target_kind");
    }

    #[test]
    fn canonical_links_and_view_links_are_permutation_invariant_and_deduplicating(
        links in prop::collection::vec(arb_link(), 0..=10),
    ) {
        let mut rev_dup = links.clone();
        rev_dup.reverse();
        if let Some(first) = links.first() {
            rev_dup.push(first.clone());
        }

        let c1 = canonical_links(&links).unwrap();
        let c2 = canonical_links(&rev_dup).unwrap();
        prop_assert_eq!(&c1, &c2);

        let mut view = BTreeMap::new();
        set_view_links(&mut view, &links).unwrap();
        if c1.is_empty() {
            prop_assert!(!view.contains_key(LINKS_VIEW_KEY));
        } else {
            prop_assert!(view.contains_key(LINKS_VIEW_KEY));
        }
        prop_assert_eq!(view_links(&view).unwrap(), c1.clone());

        // Setting empty links clears LINKS_VIEW_KEY cleanly.
        set_view_links(&mut view, &[]).unwrap();
        prop_assert!(!view.contains_key(LINKS_VIEW_KEY));
        prop_assert!(view_links(&view).unwrap().is_empty());
    }

    #[test]
    fn resolve_links_preserves_order_and_marks_dangling_without_error(
        links in prop::collection::vec(arb_link(), 0..=8),
    ) {
        let all_resolved = resolve_links(&links, |_| true);
        let all_dangling = resolve_links(&links, |_| false);
        prop_assert_eq!(all_resolved.len(), links.len());
        prop_assert_eq!(all_dangling.len(), links.len());

        for (i, link) in links.iter().enumerate() {
            prop_assert_eq!(
                &all_resolved[i],
                &LinkResolution::Resolved {
                    target: link.target.clone()
                }
            );
            prop_assert!(!all_resolved[i].is_dangling());
            prop_assert_eq!(all_resolved[i].target(), &link.target);

            prop_assert_eq!(
                &all_dangling[i],
                &LinkResolution::Dangling {
                    target: link.target.clone()
                }
            );
            prop_assert!(all_dangling[i].is_dangling());
            prop_assert_eq!(
                resolve_link(link, |t| t.kind() == "path").is_dangling(),
                link.target.kind() != "path"
            );
        }
    }
}
