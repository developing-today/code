//! Additive property-based audit suite for `id_store::related_links`
//! (run `205556`, Refs #4405, #20785, #11419, #9114, #9107).
//!
//! Verifies `PathRef` validation and NFC vs Exact comparison semantics,
//! `is_valid_relation`, `LinkTarget` and `RelatedLink` CBOR value
//! round-trips, `canonical_links` permutation invariance and exact
//! deduplication, `set_view_links`/`view_links` non-lossy metadata
//! preservation, and `resolve_link`/`resolve_links` dangling-target
//! handling.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeMap;

use proptest::prelude::*;

use id_core::canonical_cbor::Value;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_store::related_links::{
    LINKS_VIEW_KEY, LinkError, LinkResolution, LinkTarget, MAX_PATH_REF_BYTES, PathComparison,
    PathRef, RelatedLink, canonical_links, is_valid_relation, resolve_link, resolve_links,
    set_view_links, view_links,
};

fn valid_segment() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,12}"
}

fn valid_rel_path() -> impl Strategy<Value = String> {
    prop::collection::vec(valid_segment(), 1..=5).prop_map(|segs| segs.join("/"))
}

fn valid_relation() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}"
}

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_target() -> impl Strategy<Value = LinkTarget> {
    prop_oneof![
        arb_bytes32().prop_map(|digest| LinkTarget::ContentRef(ContentId::new(
            HashProfile::RawBlake3_256,
            digest,
        ))),
        arb_bytes32().prop_map(|digest| {
            LinkTarget::SnapshotRef(EnvelopeId::from_content_id(ContentId::new(
                HashProfile::RawBlake3_256,
                digest,
            )))
        }),
        valid_rel_path().prop_map(|p| LinkTarget::PathRef(PathRef::new(&p).unwrap())),
    ]
}

fn arb_related_link() -> impl Strategy<Value = RelatedLink> {
    (valid_relation(), arb_target()).prop_map(|(rel, target)| RelatedLink::new(rel, target))
}

proptest! {
    #[test]
    fn valid_relative_paths_accepted_and_exact_reflexive(path in valid_rel_path()) {
        let pref = PathRef::new(&path).unwrap();
        prop_assert_eq!(pref.as_str(), path.as_str());
        prop_assert!(pref.same_target(&pref, PathComparison::Exact));
        prop_assert!(pref.same_target(&pref, PathComparison::Nfc));
        prop_assert_eq!(pref.comparison_key(PathComparison::Exact), path);
    }

    #[test]
    fn leading_slash_and_dot_segments_rejected(seg in valid_segment()) {
        let leading = format!("/{seg}");
        let matched = matches!(
            PathRef::new(&leading),
            Err(LinkError::InvalidPathRef { .. })
        );
        prop_assert!(matched);

        let double_slash = format!("{seg}//{seg}");
        let matched = matches!(
            PathRef::new(&double_slash),
            Err(LinkError::InvalidPathRef { .. })
        );
        prop_assert!(matched);

        let dot = format!("{seg}/./{seg}");
        let matched = matches!(
            PathRef::new(&dot),
            Err(LinkError::InvalidPathRef { .. })
        );
        prop_assert!(matched);

        let dotdot = format!("{seg}/../{seg}");
        let matched = matches!(
            PathRef::new(&dotdot),
            Err(LinkError::InvalidPathRef { .. })
        );
        prop_assert!(matched);
    }

    #[test]
    fn valid_relations_match_open_vocabulary_rule(rel in valid_relation()) {
        prop_assert!(is_valid_relation(&rel));
    }

    #[test]
    fn uppercase_or_digit_leading_relations_fail_validator(
        prefix in "[A-Z0-9_-]",
        tail in "[a-z0-9_-]{0,8}",
    ) {
        let rel = format!("{prefix}{tail}");
        prop_assert!(!is_valid_relation(&rel));
    }

    #[test]
    fn related_link_value_round_trip(link in arb_related_link()) {
        let val = link.to_value();
        let decoded = RelatedLink::from_value(&val).unwrap();
        prop_assert_eq!(decoded, link);
    }

    #[test]
    fn canonical_links_is_idempotent_and_permutation_invariant(
        links in prop::collection::vec(arb_related_link(), 0..=12),
    ) {
        let c1 = canonical_links(&links).unwrap();
        let c2 = canonical_links(&c1).unwrap();
        prop_assert_eq!(&c1, &c2);

        let mut reversed = links.clone();
        reversed.reverse();
        let c_rev = canonical_links(&reversed).unwrap();
        prop_assert_eq!(&c1, &c_rev);

        let mut doubled = links.clone();
        doubled.extend(links);
        let c_dup = canonical_links(&doubled).unwrap();
        prop_assert_eq!(&c1, &c_dup);
    }

    #[test]
    fn set_and_view_links_preserve_unrelated_view_entries(
        links in prop::collection::vec(arb_related_link(), 0..=8),
        extra_key in "[a-z][a-z0-9_]{1,10}",
        extra_val in "[a-zA-Z0-9 ]{0,20}",
    ) {
        prop_assume!(extra_key != LINKS_VIEW_KEY);
        let mut view = BTreeMap::new();
        view.insert(extra_key.clone(), Value::Text(extra_val.clone()));

        set_view_links(&mut view, &links).unwrap();
        prop_assert_eq!(view.get(&extra_key), Some(&Value::Text(extra_val)));

        let read_back = view_links(&view).unwrap();
        prop_assert_eq!(read_back, canonical_links(&links).unwrap());
    }

    #[test]
    fn resolve_links_preserves_order_and_dangling_targets(
        links in prop::collection::vec(arb_related_link(), 0..=10),
        resolve_even in any::<bool>(),
    ) {
        let resolved = resolve_links(&links, |target| {
            let bytes = target.canonical_bytes().unwrap();
            let is_even = bytes.first().copied().unwrap_or(0) % 2 == 0;
            if is_even == resolve_even {
                Some(bytes.len())
            } else {
                None
            }
        });
        prop_assert_eq!(resolved.len(), links.len());
        for (link, res) in links.iter().zip(resolved.iter()) {
            prop_assert_eq!(res.target(), &link.target);
            let single = resolve_link(link, |target| {
                let bytes = target.canonical_bytes().unwrap();
                let is_even = bytes.first().copied().unwrap_or(0) % 2 == 0;
                if is_even == resolve_even {
                    Some(bytes.len())
                } else {
                    None
                }
            });
            prop_assert_eq!(res, &single);
            match res {
                LinkResolution::Resolved { .. } => prop_assert!(!res.is_dangling()),
                LinkResolution::Dangling { .. } => prop_assert!(res.is_dangling()),
            }
        }
    }
}

#[test]
fn path_ref_enforces_byte_limit_and_nfc_vs_exact() {
    let over = "a".repeat(MAX_PATH_REF_BYTES + 1);
    let err = PathRef::new(&over).unwrap_err();
    assert!(matches!(err, LinkError::ResourceLimit { .. }));
    assert_eq!(err.class(), "resource_limit");

    // Precomposed vs decomposed "cafe\u{0301}"
    let nfc = PathRef::new("docs/caf\u{00e9}.md").unwrap();
    let nfd = PathRef::new("docs/cafe\u{0301}.md").unwrap();
    assert!(!nfc.same_target(&nfd, PathComparison::Exact));
    assert!(nfc.same_target(&nfd, PathComparison::Nfc));
}
