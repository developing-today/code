//! Pass-4 property-based audit tests for `id_store::related_links` (run 175801).
//!
//! Refs #10242, #10254, #11418, #11419, #9083, #9095, #9107, #9113, #9114.
//!
//! Validates:
//! - `PathRef` verbatim storage (never Unicode-normalized on write), exact vs
//!   NFC comparison semantics (`PathComparison::Exact` vs `PathComparison::Nfc`),
//!   exact `MAX_PATH_REF_BYTES` boundary acceptance vs `ResourceLimit` rejection,
//!   and syntax rejection (`InvalidPathRef` / `invalid_path_ref`).
//! - `LinkTarget` CBOR value round-tripping, `UnsupportedTargetKind` rejection
//!   (`unsupported_target_kind`), and unknown critical field rejection (`malformed`).
//! - `canonical_links` permutation invariance, idempotence, strict canonical
//!   `(relation, target.canonical_bytes())` ordering, duplicate collapse, and
//!   verbatim preservation of open-vocabulary relations.
//! - `set_view_links` / `view_links` round-trip preservation of unrelated view
//!   keys, key removal on empty link sets, and malformed entry rejection.
//! - `resolve_link` / `resolve_links` first-class dangling semantics and order
//!   preservation, plus `is_valid_relation` ASCII grammar checks.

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
    "[a-zA-Z0-9_-]{1,14}"
}

fn arb_valid_path() -> impl Strategy<Value = String> {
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
        arb_valid_path().prop_map(|p| LinkTarget::PathRef(PathRef::new(&p).unwrap())),
    ]
}

fn arb_open_relation() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-z][a-z0-9_-]{0,16}",
        "[A-Z][a-zA-Z0-9:./_-]{0,16}",
    ]
}

fn arb_link() -> impl Strategy<Value = RelatedLink> {
    (arb_open_relation(), arb_target())
        .prop_map(|(relation, target)| RelatedLink::new(relation, target))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `PathRef` must preserve author spelling verbatim (never normalizing
    /// Unicode at write time), distinguish composed vs decomposed spellings
    /// under `PathComparison::Exact`, equate them under `PathComparison::Nfc`,
    /// accept exact `MAX_PATH_REF_BYTES`, and reject overflow or bad syntax
    /// with the documented failure classes.
    #[test]
    fn prop_path_ref_nfc_vs_exact_and_boundary_lengths(
        prefix in arb_segment(),
        suffix in arb_segment(),
        extra_bytes in 1usize..=64usize,
    ) {
        let composed_raw = format!("{prefix}/caf\u{00E9}/{suffix}");
        let decomposed_raw = format!("{prefix}/cafe\u{0301}/{suffix}");

        let composed = PathRef::new(&composed_raw).unwrap();
        let decomposed = PathRef::new(&decomposed_raw).unwrap();

        prop_assert_eq!(composed.as_str(), composed_raw.as_str());
        prop_assert_eq!(decomposed.as_str(), decomposed_raw.as_str());
        prop_assert!(!composed.same_target(&decomposed, PathComparison::Exact));
        prop_assert!(composed.same_target(&decomposed, PathComparison::Nfc));
        prop_assert_eq!(
            composed.comparison_key(PathComparison::Nfc),
            decomposed.comparison_key(PathComparison::Nfc),
        );

        // Exact cap is accepted; cap + extra is rejected as resource_limit.
        let at_cap = "a".repeat(MAX_PATH_REF_BYTES);
        prop_assert_eq!(PathRef::new(&at_cap).unwrap().as_str().len(), MAX_PATH_REF_BYTES);

        let over_cap = "a".repeat(MAX_PATH_REF_BYTES + extra_bytes);
        let err = PathRef::new(&over_cap).unwrap_err();
        prop_assert_eq!(err.class(), "resource_limit");
        // Hoisted out of prop_assert!: struct pattern read as format capture.
        let resource_limit = matches!(
            err,
            LinkError::ResourceLimit { limit, actual }
                if limit == MAX_PATH_REF_BYTES && actual == MAX_PATH_REF_BYTES + extra_bytes
        );
        prop_assert!(resource_limit);

        // Leading '/', trailing '/', empty segment, '.', and '..' are invalid_path_ref.
        for bad in [
            format!("/{prefix}"),
            format!("{prefix}/"),
            format!("{prefix}//{suffix}"),
            format!("{prefix}/./{suffix}"),
            format!("{prefix}/../{suffix}"),
            ".".to_owned(),
            "..".to_owned(),
            String::new(),
        ] {
            let bad_err = PathRef::new(&bad).unwrap_err();
            prop_assert_eq!(bad_err.class(), "invalid_path_ref");
            let invalid = matches!(bad_err, LinkError::InvalidPathRef { .. });
            prop_assert!(invalid);
        }
    }

    /// `LinkTarget` and `RelatedLink` values must round-trip losslessly through
    /// canonical CBOR `Value`, while unknown target kinds fail with
    /// `unsupported_target_kind` and extra critical fields fail as `malformed`.
    #[test]
    fn prop_target_and_link_cbor_roundtrip_and_rejection(
        link in arb_link(),
        bad_kind in "[a-z]{1,12}".prop_filter(
            "must not be a built-in target kind",
            |k| !matches!(k.as_str(), "content" | "snapshot" | "path" | "location"),
        ),
        extra_key in "[a-z]{1,10}".prop_filter(
            "must not be a known link key",
            |k| !matches!(k.as_str(), "relation" | "target"),
        ),
    ) {
        let target_val = link.target.to_value();
        let decoded_target = LinkTarget::from_value(&target_val).unwrap();
        prop_assert_eq!(&decoded_target, &link.target);
        prop_assert_eq!(
            decoded_target.canonical_bytes().unwrap(),
            link.target.canonical_bytes().unwrap(),
        );

        let link_val = link.to_value();
        let decoded_link = RelatedLink::from_value(&link_val).unwrap();
        prop_assert_eq!(&decoded_link, &link);

        let bad_target_val = Value::Map(vec![(
            Value::Text("kind".to_owned()),
            Value::Text(bad_kind.clone()),
        )]);
        let kind_err = LinkTarget::from_value(&bad_target_val).unwrap_err();
        prop_assert_eq!(kind_err.class(), "unsupported_target_kind");
        prop_assert_eq!(kind_err, LinkError::UnsupportedTargetKind { kind: bad_kind });

        if let Value::Map(mut entries) = link_val {
            entries.push((Value::Text(extra_key), Value::Bool(true)));
            let field_err = RelatedLink::from_value(&Value::Map(entries)).unwrap_err();
            prop_assert_eq!(field_err.class(), "malformed");
        }
    }

    /// `canonical_links` must be permutation-invariant, idempotent, strictly
    /// sorted by `(relation, target.canonical_bytes())` with exact duplicates
    /// collapsed; `set_view_links` / `view_links` must preserve unrelated view
    /// entries and delete `LINKS_VIEW_KEY` when setting an empty link set.
    #[test]
    fn prop_canonical_links_permutation_idempotence_and_view_roundtrip(
        links in prop::collection::vec(arb_link(), 0..=16),
        extra_view_key in "[a-z][a-z0-9_]{1,10}".prop_filter(
            "must not collide with LINKS_VIEW_KEY",
            |k| k != LINKS_VIEW_KEY,
        ),
        extra_view_val in "[a-zA-Z0-9_-]{0,20}",
    ) {
        let canonical = canonical_links(&links).unwrap();
        let mut reversed = links.clone();
        reversed.reverse();
        let canonical_rev = canonical_links(&reversed).unwrap();
        prop_assert_eq!(&canonical, &canonical_rev);

        // Idempotence and duplicate collapse.
        let mut doubled = links.clone();
        doubled.extend(links.iter().cloned());
        prop_assert_eq!(canonical_links(&doubled).unwrap(), canonical.clone());
        prop_assert_eq!(canonical_links(&canonical).unwrap(), canonical.clone());

        // Strict ordering by (relation, canonical target bytes).
        for pair in canonical.windows(2) {
            let left = (&pair[0].relation, pair[0].target.canonical_bytes().unwrap());
            let right = (&pair[1].relation, pair[1].target.canonical_bytes().unwrap());
            prop_assert!(left < right);
        }

        // View round-trip preserves sibling entries and omits key when empty.
        let mut view = BTreeMap::new();
        view.insert(extra_view_key.clone(), Value::Text(extra_view_val.clone()));
        set_view_links(&mut view, &links).unwrap();
        prop_assert_eq!(
            view.get(&extra_view_key),
            Some(&Value::Text(extra_view_val.clone())),
        );
        if canonical.is_empty() {
            prop_assert!(!view.contains_key(LINKS_VIEW_KEY));
        } else {
            prop_assert!(view.contains_key(LINKS_VIEW_KEY));
        }
        prop_assert_eq!(view_links(&view).unwrap(), canonical);

        set_view_links(&mut view, &[]).unwrap();
        prop_assert!(!view.contains_key(LINKS_VIEW_KEY));
        prop_assert!(view_links(&view).unwrap().is_empty());

        // Non-array LINKS_VIEW_KEY fails cleanly with malformed class.
        view.insert(LINKS_VIEW_KEY.to_owned(), Value::Bool(false));
        let err = view_links(&view).unwrap_err();
        prop_assert_eq!(err.class(), "malformed");
        let field_err = matches!(
            err,
            LinkError::Field { field: "related_links", .. }
        );
        prop_assert!(field_err);
    }

    /// `resolve_links` must preserve order, return `LinkResolution::Resolved`
    /// or `LinkResolution::Dangling` matching the caller's existence predicate,
    /// and carry the exact target without pruning or erroring on dangling links.
    #[test]
    fn prop_resolve_links_order_and_dangling_semantics(
        links in prop::collection::vec(arb_link(), 0..=16),
        resolve_paths in any::<bool>(),
        resolve_content in any::<bool>(),
    ) {
        let predicate = |target: &LinkTarget| match target {
            LinkTarget::PathRef(_) => resolve_paths,
            LinkTarget::ContentRef(_) => resolve_content,
            LinkTarget::SnapshotRef(_) | LinkTarget::LocationRef(_) => false,
        };

        let resolutions = resolve_links(&links, predicate);
        prop_assert_eq!(resolutions.len(), links.len());
        for (link, res) in links.iter().zip(resolutions.iter()) {
            let single = resolve_link(link, predicate);
            prop_assert_eq!(res, &single);
            prop_assert_eq!(res.target(), &link.target);
            let expected_exists = predicate(&link.target);
            prop_assert_eq!(res.is_dangling(), !expected_exists);
            if expected_exists {
                let resolved = matches!(res, LinkResolution::Resolved { .. });
                prop_assert!(resolved);
            } else {
                let dangling = matches!(res, LinkResolution::Dangling { .. });
                prop_assert!(dangling);
            }
        }
    }

    /// `is_valid_relation` must accept `[a-z][a-z0-9_-]*` and reject empty,
    /// uppercase-leading, digit-leading, or punctuation-containing strings.
    #[test]
    fn prop_is_valid_relation_grammar(
        valid in "[a-z][a-z0-9_-]{0,20}",
        upper_lead in "[A-Z][a-z0-9_-]{0,12}",
        digit_lead in "[0-9][a-z0-9_-]{0,12}",
        bad_suffix in "[a-z][a-z0-9]{0,8}[ :/@.][a-z0-9]{0,6}",
    ) {
        prop_assert!(is_valid_relation(&valid));
        prop_assert!(!is_valid_relation(""));
        prop_assert!(!is_valid_relation(&upper_lead));
        prop_assert!(!is_valid_relation(&digit_lead));
        prop_assert!(!is_valid_relation(&bad_suffix));
    }
}
