//! Property-based audit suite for `id_store::related_links`.
//!
//! Run telemetry:
//! - Active runtime model: Gemini (runtime only exposes generic name `Gemini`)
//! - UTC timestamp: 2026-12-24T22:36:27Z
//! - Local timestamp: 2026-12-24T16:36:27-06:00 (America/Chicago)
//! - Target module: `pkgs/id/crates/id-store/src/related_links.rs`
//!
//! Invariants covered:
//! 1. `PathRef::new` syntax rules, `MAX_PATH_REF_BYTES` cap, and `Exact` vs. `Nfc`
//!    comparison keys without mutating stored spelling.
//! 2. `canonical_links` permutation invariance, deduplication, and idempotence.
//! 3. `set_view_links` / `view_links` round-trip and empty-set key removal.
//! 4. `resolve_links` read-only `Resolved` vs. `Dangling` preservation.
//! 5. `LinkTarget::from_value` rejection of unsupported target kinds with
//!    stable `unsupported_target_kind` error class.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_core::canonical_cbor::Value;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_store::related_links::{
    LINKS_VIEW_KEY, LinkError, LinkResolution, LinkTarget, MAX_PATH_REF_BYTES, PathComparison,
    PathRef, RelatedLink, canonical_links, is_valid_relation, resolve_links, set_view_links,
    view_links,
};
use proptest::prelude::*;

fn segment_strategy() -> impl Strategy<Value = String> {
    prop::string::string_regex("[a-zA-Z0-9_-]{1,12}").unwrap()
}

fn valid_path_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(segment_strategy(), 1..=5).prop_map(|segs| segs.join("/"))
}

fn relation_strategy() -> impl Strategy<Value = String> {
    prop::string::string_regex("[a-z][a-z0-9_-]{0,12}").unwrap()
}

fn link_target_strategy() -> impl Strategy<Value = LinkTarget> {
    prop_oneof![
        any::<[u8; 32]>().prop_map(|digest| LinkTarget::ContentRef(ContentId::new(
            HashProfile::RawBlake3_256,
            digest
        ))),
        any::<[u8; 32]>().prop_map(|digest| {
            LinkTarget::SnapshotRef(EnvelopeId::from_content_id(ContentId::new(
                HashProfile::RawBlake3_256,
                digest,
            )))
        }),
        valid_path_strategy().prop_map(|p| LinkTarget::PathRef(PathRef::new(&p).unwrap())),
    ]
}

fn related_link_strategy() -> impl Strategy<Value = RelatedLink> {
    (relation_strategy(), link_target_strategy())
        .prop_map(|(rel, target)| RelatedLink::new(rel, target))
}

proptest! {
    #[test]
    fn path_ref_syntax_cap_and_comparison_invariants(
        path in valid_path_strategy(),
        extra_bytes in 1usize..=64,
    ) {
        let parsed = PathRef::new(&path).unwrap();
        prop_assert_eq!(parsed.as_str(), path.as_str());
        prop_assert_eq!(parsed.comparison_key(PathComparison::Exact), path.as_str());
        prop_assert!(parsed.same_target(&parsed, PathComparison::Exact));
        prop_assert!(parsed.same_target(&parsed, PathComparison::Nfc));

        let leading = format!("/{path}");
        let err_leading = PathRef::new(&leading).unwrap_err();
        prop_assert!(matches!(err_leading, LinkError::InvalidPathRef { .. }), "expected LinkError::InvalidPathRef");
        prop_assert_eq!(err_leading.class(), "invalid_path_ref");

        let dotdot = format!("{path}/../escape");
        let err_dotdot = PathRef::new(&dotdot).unwrap_err();
        prop_assert!(matches!(err_dotdot, LinkError::InvalidPathRef { .. }), "expected LinkError::InvalidPathRef");
        prop_assert_eq!(err_dotdot.class(), "invalid_path_ref");

        let empty_seg = format!("{path}//tail");
        let err_empty = PathRef::new(&empty_seg).unwrap_err();
        prop_assert!(matches!(err_empty, LinkError::InvalidPathRef { .. }), "expected LinkError::InvalidPathRef");

        let oversized = "a".repeat(MAX_PATH_REF_BYTES + extra_bytes);
        let err_cap = PathRef::new(&oversized).unwrap_err();
        prop_assert!(matches!(
            err_cap,
            LinkError::ResourceLimit { limit, actual }
                if limit == MAX_PATH_REF_BYTES && actual == MAX_PATH_REF_BYTES + extra_bytes
        ), "expected LinkError::ResourceLimit");
        prop_assert_eq!(err_cap.class(), "resource_limit");
    }

    #[test]
    fn canonical_links_is_permutation_invariant_deduplicating_and_idempotent(
        links in prop::collection::vec(related_link_strategy(), 0..=16),
    ) {
        let mut reversed = links.clone();
        reversed.reverse();

        let mut duplicated = links.clone();
        duplicated.extend(links.iter().cloned());

        let c_orig = canonical_links(&links).unwrap();
        let c_rev = canonical_links(&reversed).unwrap();
        let c_dup = canonical_links(&duplicated).unwrap();
        let c_idem = canonical_links(&c_orig).unwrap();

        prop_assert_eq!(&c_orig, &c_rev);
        prop_assert_eq!(&c_orig, &c_dup);
        prop_assert_eq!(&c_orig, &c_idem);
        prop_assert!(c_orig.len() <= links.len());
    }

    #[test]
    fn view_links_roundtrip_and_empty_removal(
        links in prop::collection::vec(related_link_strategy(), 1..=12),
    ) {
        for link in &links {
            prop_assert!(is_valid_relation(&link.relation));
        }

        let mut view: BTreeMap<String, Value> = BTreeMap::new();
        set_view_links(&mut view, &links).unwrap();
        prop_assert!(view.contains_key(LINKS_VIEW_KEY));

        let read_back = view_links(&view).unwrap();
        let expected = canonical_links(&links).unwrap();
        prop_assert_eq!(read_back, expected);

        set_view_links(&mut view, &[]).unwrap();
        prop_assert!(!view.contains_key(LINKS_VIEW_KEY));
        prop_assert!(view_links(&view).unwrap().is_empty());
    }

    #[test]
    fn resolve_links_preserves_order_and_dangling_targets(
        links in prop::collection::vec(related_link_strategy(), 0..=12),
        keep_paths in any::<bool>(),
    ) {
        let resolved = resolve_links(&links, |target| match target {
            LinkTarget::PathRef(_) => keep_paths,
            _ => !keep_paths,
        });
        prop_assert_eq!(resolved.len(), links.len());
        for (link, res) in links.iter().zip(resolved.iter()) {
            prop_assert_eq!(res.target(), &link.target);
            let expected_exists = match &link.target {
                LinkTarget::PathRef(_) => keep_paths,
                _ => !keep_paths,
            };
            prop_assert_eq!(res.is_dangling(), !expected_exists);
            if expected_exists {
                prop_assert!(matches!(res, LinkResolution::Resolved { .. }), "expected LinkResolution::Resolved");
            } else {
                prop_assert!(matches!(res, LinkResolution::Dangling { .. }), "expected LinkResolution::Dangling");
            }
        }
    }

    #[test]
    fn unsupported_target_kind_is_rejected_with_stable_class(
        bad_kind in "[a-z_]{1,16}".prop_filter(
            "must not be a known target kind",
            |k| !matches!(k.as_str(), "content" | "snapshot" | "path" | "location"),
        ),
    ) {
        let value = Value::Map(vec![(
            Value::Text("kind".to_owned()),
            Value::Text(bad_kind.clone()),
        )]);
        let err = LinkTarget::from_value(&value).unwrap_err();
        prop_assert!(matches!(
            err,
            LinkError::UnsupportedTargetKind { ref kind } if kind == &bad_kind
        ), "expected LinkError::UnsupportedTargetKind");
        prop_assert_eq!(err.class(), "unsupported_target_kind");
    }
}
