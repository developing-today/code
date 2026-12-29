//! Property-based audit tests for `id_store::related_links` (run 173116).
//!
//! Refs #10242, #10254, #11418, #11419, #9095, #9107, #9113, #9114.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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

fn arb_segment() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,12}"
}

fn arb_valid_path_str() -> impl Strategy<Value = String> {
    prop::collection::vec(arb_segment(), 1..=5).prop_map(|segs| segs.join("/"))
}

fn arb_target() -> impl Strategy<Value = LinkTarget> {
    prop_oneof![
        any::<[u8; 32]>()
            .prop_map(|d| LinkTarget::ContentRef(ContentId::new(HashProfile::RawBlake3_256, d))),
        any::<[u8; 32]>().prop_map(|d| {
            LinkTarget::SnapshotRef(EnvelopeId::from_content_id(ContentId::new(
                HashProfile::RawBlake3_256,
                d,
            )))
        }),
        arb_valid_path_str().prop_map(|p| LinkTarget::PathRef(PathRef::new(&p).unwrap())),
    ]
}

fn arb_link() -> impl Strategy<Value = RelatedLink> {
    ("[a-z][a-z0-9_-]{0,12}", arb_target())
        .prop_map(|(relation, target)| RelatedLink::new(relation, target))
}

proptest! {
    /// Valid relative paths construct `PathRef`, preserve exact spelling, and
    /// satisfy reflexive/symmetric comparison under both `Exact` and `Nfc`.
    #[test]
    fn path_ref_accepts_valid_relative_paths_and_enforces_size_cap(
        path_str in arb_valid_path_str(),
        extra_bytes in 1usize..=64usize,
    ) {
        let pr = PathRef::new(&path_str).unwrap();
        prop_assert_eq!(pr.as_str(), path_str.as_str());
        prop_assert_eq!(pr.to_string(), path_str.clone());
        prop_assert!(pr.same_target(&pr, PathComparison::Exact));
        prop_assert!(pr.same_target(&pr, PathComparison::Nfc));

        // Leading slash, empty segment, `.`, and `..` are always rejected.
        let leading = format!("/{path_str}");
        prop_assert!(matches!(PathRef::new(&leading), Err(LinkError::InvalidPathRef { .. })), "expected Err");
        let dot = format!("{path_str}/.");
        prop_assert!(matches!(PathRef::new(&dot), Err(LinkError::InvalidPathRef { .. })), "expected Err");
        let dotdot = format!("{path_str}/..");
        prop_assert!(matches!(PathRef::new(&dotdot), Err(LinkError::InvalidPathRef { .. })), "expected Err");
        let empty_seg = format!("{path_str}//x");
        prop_assert!(matches!(PathRef::new(&empty_seg), Err(LinkError::InvalidPathRef { .. })), "expected Err");

        // Exceeding MAX_PATH_REF_BYTES returns ResourceLimit (class "resource_limit").
        let oversized = "a".repeat(MAX_PATH_REF_BYTES + extra_bytes);
        let err = PathRef::new(&oversized).unwrap_err();
        prop_assert_eq!(err.class(), "resource_limit");
        prop_assert!(matches!(
            err,
            LinkError::ResourceLimit { limit, actual }
                if limit == MAX_PATH_REF_BYTES && actual == MAX_PATH_REF_BYTES + extra_bytes
        ), "expected LinkError::ResourceLimit");
    }

    /// `canonical_links` is idempotent, permutation-invariant, and collapses exact
    /// duplicates; `set_view_links` + `view_links` round-trip canonical links and
    /// remove `LINKS_VIEW_KEY` when empty.
    #[test]
    fn canonical_links_and_view_roundtrip_are_order_independent(
        links in prop::collection::vec(arb_link(), 0..=10),
    ) {
        let mut reversed = links.clone();
        reversed.reverse();
        let mut duplicated = links.clone();
        duplicated.extend(links.iter().cloned());

        let c_fwd = canonical_links(&links).unwrap();
        let c_rev = canonical_links(&reversed).unwrap();
        let c_dup = canonical_links(&duplicated).unwrap();

        prop_assert_eq!(&c_fwd, &c_rev);
        prop_assert_eq!(&c_fwd, &c_dup);
        prop_assert_eq!(canonical_links(&c_fwd).unwrap(), c_fwd.clone());

        let mut view: BTreeMap<String, Value> = BTreeMap::new();
        set_view_links(&mut view, &links).unwrap();
        if c_fwd.is_empty() {
            prop_assert!(!view.contains_key(LINKS_VIEW_KEY));
            prop_assert!(view_links(&view).unwrap().is_empty());
        } else {
            prop_assert!(view.contains_key(LINKS_VIEW_KEY));
            prop_assert_eq!(view_links(&view).unwrap(), c_fwd);
        }

        // Clearing with an empty slice removes LINKS_VIEW_KEY.
        set_view_links(&mut view, &[]).unwrap();
        prop_assert!(!view.contains_key(LINKS_VIEW_KEY));
    }

    /// `LinkTarget::from_value` rejects any unknown `kind` tag with
    /// `UnsupportedTargetKind` (`class() == "unsupported_target_kind"`).
    #[test]
    fn unsupported_target_kind_is_rejected(
        kind in "[a-z_]{1,16}".prop_filter("not a valid kind", |k| {
            !matches!(k.as_str(), "content" | "snapshot" | "path" | "location")
        }),
    ) {
        let val = Value::Map(vec![(Value::Text("kind".to_owned()), Value::Text(kind.clone()))]);
        let err = LinkTarget::from_value(&val).unwrap_err();
        prop_assert_eq!(err.class(), "unsupported_target_kind");
        prop_assert_eq!(err, LinkError::UnsupportedTargetKind { kind });
    }

    /// `resolve_link` and `resolve_links` classify every link deterministically
    /// as `Resolved` or `Dangling` while preserving target verbatim and order.
    #[test]
    fn resolve_links_preserves_order_and_dangling_targets(
        links in prop::collection::vec(arb_link(), 0..=8),
    ) {
        let is_path = |t: &LinkTarget| matches!(t, LinkTarget::PathRef(_));
        let results = resolve_links(&links, is_path);
        prop_assert_eq!(results.len(), links.len());
        for (link, res) in links.iter().zip(results.iter()) {
            prop_assert_eq!(res.target(), &link.target);
            prop_assert_eq!(res.is_dangling(), !is_path(&link.target));
            prop_assert_eq!(resolve_link(link, is_path), res.clone());
            match res {
                LinkResolution::Resolved { target } => prop_assert_eq!(target, &link.target),
                LinkResolution::Dangling { target } => prop_assert_eq!(target, &link.target),
            }
        }
    }

    /// `is_valid_relation` matches `[a-z][a-z0-9_-]*` exactly.
    #[test]
    fn is_valid_relation_matches_ascii_lowercase_grammar(s in "[a-zA-Z0-9_ -]{0,16}") {
        let expected = !s.is_empty()
            && s.as_bytes()[0].is_ascii_lowercase()
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-');
        prop_assert_eq!(is_valid_relation(&s), expected);
    }
}

#[test]
fn path_ref_exact_vs_nfc_distinguishes_or_equates_combining_accent() {
    let composed = PathRef::new("caf\u{00e9}/note.md").unwrap();
    let decomposed = PathRef::new("cafe\u{0301}/note.md").unwrap();
    assert!(!composed.same_target(&decomposed, PathComparison::Exact));
    assert!(composed.same_target(&decomposed, PathComparison::Nfc));
}
