#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit suite for `id_store::related_links` (Pass 5 Batch 14, 2026-12-31T15:57:59Z).
//!
//! Covers:
//! - `PathRef` syntax validation, `MAX_PATH_REF_BYTES` cap, error classes, and `Exact` vs `Nfc` comparison.
//! - `LinkTarget` and `RelatedLink` canonical CBOR round-trip and `UnsupportedTargetKind` rejection.
//! - `canonical_links`, `set_view_links`, and `view_links` permutation/duplicate invariance and empty-set removal.
//! - `resolve_links` target preservation and `Resolved` vs `Dangling` classification.

use std::collections::BTreeMap;

use id_core::canonical_cbor::Value;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_store::related_links::{
    LINKS_VIEW_KEY, LinkError, LinkTarget, MAX_PATH_REF_BYTES, PathComparison, PathRef,
    RelatedLink, canonical_links, resolve_links, set_view_links, view_links,
};
use proptest::prelude::*;

fn arb_path_segment() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,12}"
}

fn arb_valid_path_ref() -> impl Strategy<Value = PathRef> {
    prop::collection::vec(arb_path_segment(), 1..5).prop_filter_map("valid PathRef", |segs| {
        let joined = segs.join("/");
        PathRef::new(&joined).ok()
    })
}

fn content_id(bytes: &[u8]) -> ContentId {
    ContentId::of_bytes(HashProfile::RawBlake3_256, bytes)
        .expect("raw-blake3-256 digest of any bytes succeeds")
}

fn arb_link_target() -> impl Strategy<Value = LinkTarget> {
    prop_oneof![
        prop::collection::vec(any::<u8>(), 1..16)
            .prop_map(|bytes| LinkTarget::ContentRef(content_id(&bytes))),
        prop::collection::vec(any::<u8>(), 1..16).prop_map(|bytes| {
            LinkTarget::SnapshotRef(EnvelopeId::from_content_id(content_id(&bytes)))
        }),
        arb_valid_path_ref().prop_map(LinkTarget::PathRef),
    ]
}

fn arb_related_link() -> impl Strategy<Value = RelatedLink> {
    (
        prop_oneof![
            Just("derived_from".to_owned()),
            Just("supersedes".to_owned()),
            Just("custom-rel-v1".to_owned()),
            "[a-z][a-z0-9_-]{0,12}",
        ],
        arb_link_target(),
    )
        .prop_map(|(relation, target)| RelatedLink::new(relation, target))
}

proptest! {
    #[test]
    fn path_ref_syntax_bounds_and_comparison_modes(
        segs in prop::collection::vec(arb_path_segment(), 1..5),
        extra_bytes in 1usize..64usize,
    ) {
        let raw = segs.join("/");
        let path_ref = PathRef::new(&raw)
            .map_err(|err| TestCaseError::fail(format!("valid PathRef::new({raw:?}) failed: {err}")))?;
        prop_assert_eq!(path_ref.as_str(), raw.as_str());
        let displayed = format!("{path_ref}");
        prop_assert_eq!(displayed.as_str(), raw.as_str());
        prop_assert!(path_ref.same_target(&path_ref, PathComparison::Exact));
        prop_assert!(path_ref.same_target(&path_ref, PathComparison::Nfc));

        // Leading slash rejected
        let leading = format!("/{raw}");
        let err_lead = PathRef::new(&leading);
        let is_invalid_path_ref = matches!(err_lead, Err(LinkError::InvalidPathRef { .. }));
        prop_assert!(is_invalid_path_ref);
        if let Err(err) = err_lead {
            prop_assert_eq!(err.class(), "invalid_path_ref");
        }

        // Empty segment, `.`, and `..` rejected
        for bad in ["", "a//b", "a/", "./a", "a/./b", "../a", "a/../b"] {
            let res = PathRef::new(bad);
            let is_invalid_path_ref = matches!(res, Err(LinkError::InvalidPathRef { .. }));
            prop_assert!(is_invalid_path_ref);
        }

        // Oversize path rejected with resource_limit
        let oversize = "a".repeat(MAX_PATH_REF_BYTES + extra_bytes);
        let err_over = PathRef::new(&oversize);
        let is_resource_limit = matches!(err_over, Err(LinkError::ResourceLimit { .. }));
        prop_assert!(is_resource_limit);
        if let Err(err) = err_over {
            prop_assert_eq!(err.class(), "resource_limit");
        }

        // Exact vs NFC comparison
        let composed = PathRef::new("docs/caf\u{00E9}.txt")
            .map_err(|err| TestCaseError::fail(format!("composed failed: {err}")))?;
        let decomposed = PathRef::new("docs/cafe\u{0301}.txt")
            .map_err(|err| TestCaseError::fail(format!("decomposed failed: {err}")))?;
        prop_assert!(!composed.same_target(&decomposed, PathComparison::Exact));
        prop_assert!(composed.same_target(&decomposed, PathComparison::Nfc));
        prop_assert_eq!(
            composed.comparison_key(PathComparison::Nfc),
            decomposed.comparison_key(PathComparison::Nfc)
        );
    }

    #[test]
    fn link_target_and_related_link_cbor_roundtrip_and_unknown_kind_rejection(
        link in arb_related_link(),
        bad_kind in "[a-z]{1,12}".prop_filter(
            "not one of the four known kinds",
            |k| !matches!(k.as_str(), "content" | "snapshot" | "path" | "location")
        ),
    ) {
        let target_val = link.target.to_value();
        let target_back = LinkTarget::from_value(&target_val)
            .map_err(|err| TestCaseError::fail(format!("LinkTarget::from_value failed: {err}")))?;
        prop_assert_eq!(&target_back, &link.target);

        let bytes_a = link
            .target
            .canonical_bytes()
            .map_err(|err| TestCaseError::fail(format!("canonical_bytes failed: {err}")))?;
        let bytes_b = link
            .target
            .canonical_bytes()
            .map_err(|err| TestCaseError::fail(format!("canonical_bytes repeat failed: {err}")))?;
        prop_assert_eq!(bytes_a, bytes_b);

        let link_val = link.to_value();
        let link_back = RelatedLink::from_value(&link_val)
            .map_err(|err| TestCaseError::fail(format!("RelatedLink::from_value failed: {err}")))?;
        prop_assert_eq!(link_back, link);

        // Unknown target kind rejected with unsupported_target_kind
        let bad_target = Value::Map(vec![(
            Value::Text("kind".to_owned()),
            Value::Text(bad_kind.clone()),
        )]);
        let err = LinkTarget::from_value(&bad_target);
        let expected_err = Err(LinkError::UnsupportedTargetKind { kind: bad_kind });
        prop_assert_eq!(&err, &expected_err);
        if let Err(e) = err {
            prop_assert_eq!(e.class(), "unsupported_target_kind");
        }
    }

    #[test]
    fn canonical_links_and_view_links_are_permutation_and_duplicate_invariant(
        links in prop::collection::vec(arb_related_link(), 0..20),
        shift in 0usize..32usize,
    ) {
        let mut permuted = links.clone();
        if !permuted.is_empty() {
            let rot = shift % permuted.len();
            permuted.rotate_left(rot);
            permuted.reverse();
            let dup = links[shift % links.len()].clone();
            permuted.push(dup);
        }

        let canon_a = canonical_links(&links)
            .map_err(|err| TestCaseError::fail(format!("canonical_links a failed: {err}")))?;
        let canon_b = canonical_links(&permuted)
            .map_err(|err| TestCaseError::fail(format!("canonical_links b failed: {err}")))?;
        prop_assert_eq!(&canon_a, &canon_b);

        // Verify strict canonical ordering and deduplication
        for pair in canon_a.windows(2) {
            let k0 = (
                pair[0].relation.as_str(),
                pair[0]
                    .target
                    .canonical_bytes()
                    .map_err(|err| TestCaseError::fail(format!("bytes failed: {err}")))?,
            );
            let k1 = (
                pair[1].relation.as_str(),
                pair[1]
                    .target
                    .canonical_bytes()
                    .map_err(|err| TestCaseError::fail(format!("bytes failed: {err}")))?,
            );
            prop_assert!(k0 < k1);
        }

        // Round-trip through view_links / set_view_links
        let mut view: BTreeMap<String, Value> = BTreeMap::new();
        set_view_links(&mut view, &links)
            .map_err(|err| TestCaseError::fail(format!("set_view_links failed: {err}")))?;
        if canon_a.is_empty() {
            prop_assert!(!view.contains_key(LINKS_VIEW_KEY));
        } else {
            prop_assert!(view.contains_key(LINKS_VIEW_KEY));
        }
        let read_back = view_links(&view)
            .map_err(|err| TestCaseError::fail(format!("view_links failed: {err}")))?;
        prop_assert_eq!(read_back, canon_a);

        // Setting empty links removes the key cleanly
        set_view_links(&mut view, &[])
            .map_err(|err| TestCaseError::fail(format!("clear set_view_links failed: {err}")))?;
        prop_assert!(!view.contains_key(LINKS_VIEW_KEY));
    }

    #[test]
    fn resolve_links_preserves_targets_and_distinguishes_dangling(
        links in prop::collection::vec(arb_related_link(), 0..20),
    ) {
        let predicate = |target: &LinkTarget| matches!(target, LinkTarget::PathRef(_));
        let resolutions = resolve_links(&links, predicate);
        prop_assert_eq!(resolutions.len(), links.len());
        for (link, res) in links.iter().zip(resolutions.iter()) {
            prop_assert_eq!(res.target(), &link.target);
            prop_assert_eq!(res.is_dangling(), !predicate(&link.target));
        }
    }
}
