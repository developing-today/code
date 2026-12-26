#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

//! Property-based audit tests for `id_store::related_links`.
//!
//! Producer batch: `id-store-audit-related-links-20261225-183113-v1` (Refs #4405).

use std::collections::BTreeMap;

use id_core::canonical_cbor::{CborError, Value};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::{LocationRef, R2Locator, TypedLocator};
use id_core::namespace_definition::NamespaceId;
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

fn arb_valid_path() -> impl Strategy<Value = String> {
    proptest::collection::vec(arb_segment(), 1..=5).prop_map(|segs| segs.join("/"))
}

fn arb_valid_relation() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,20}"
}

fn arb_link_target() -> impl Strategy<Value = LinkTarget> {
    prop_oneof![
        any::<[u8; 32]>().prop_map(|digest| {
            LinkTarget::ContentRef(ContentId::new(HashProfile::RawBlake3_256, digest))
        }),
        any::<[u8; 32]>().prop_map(|digest| {
            LinkTarget::SnapshotRef(EnvelopeId::from_content_id(ContentId::new(
                HashProfile::RawBlake3_256,
                digest,
            )))
        }),
        arb_valid_path()
            .prop_map(|raw| LinkTarget::PathRef(PathRef::new(&raw).expect("valid generated path"))),
        (
            "[a-z][a-z0-9-]{1,10}",
            "[a-z][a-z0-9-]{1,10}",
            arb_valid_path(),
            "[a-z][a-z0-9-]{1,10}",
        )
            .prop_map(|(acct, bucket, obj, ns)| {
                let loc = TypedLocator::from(
                    R2Locator::new(&acct, &bucket, &obj).expect("valid r2 locator"),
                );
                let namespace = NamespaceId::new(ns).expect("valid namespace id");
                LinkTarget::LocationRef(
                    LocationRef::new(loc, namespace, "tenant/audit").expect("valid location ref"),
                )
            }),
    ]
}

fn arb_related_link() -> impl Strategy<Value = RelatedLink> {
    (arb_valid_relation(), arb_link_target())
        .prop_map(|(relation, target)| RelatedLink::new(relation, target))
}

proptest! {
    #[test]
    fn prop_path_ref_syntax_boundaries_and_cap(
        prefix in arb_segment(),
        suffix in arb_segment(),
        extra_over in 1usize..=64,
    ) {
        // Valid relative path preserves exact spelling.
        let valid = format!("{prefix}/{suffix}");
        let parsed = PathRef::new(&valid).expect("valid relative path");
        prop_assert_eq!(parsed.as_str(), valid.as_str());
        prop_assert_eq!(parsed.to_string(), valid);

        // Exact cap boundary: MAX_PATH_REF_BYTES succeeds; MAX_PATH_REF_BYTES + extra_over fails.
        let at_cap = "a".repeat(MAX_PATH_REF_BYTES);
        prop_assert_eq!(PathRef::new(&at_cap).expect("at cap").as_str().len(), MAX_PATH_REF_BYTES);

        let over_cap = "a".repeat(MAX_PATH_REF_BYTES + extra_over);
        let cap_err = PathRef::new(&over_cap).err().expect("over cap fails");
        prop_assert_eq!(cap_err.class(), "resource_limit");
        prop_assert_eq!(
            cap_err,
            LinkError::ResourceLimit {
                limit: MAX_PATH_REF_BYTES,
                actual: MAX_PATH_REF_BYTES + extra_over,
            }
        );

        // Forbidden syntax shapes fail with InvalidPathRef ("invalid_path_ref").
        let invalid_cases = [
            String::new(),
            format!("/{prefix}"),
            format!("{prefix}/"),
            format!("{prefix}//{suffix}"),
            ".".to_owned(),
            "..".to_owned(),
            format!("{prefix}/./{suffix}"),
            format!("{prefix}/../{suffix}"),
        ];
        for bad in &invalid_cases {
            let err = PathRef::new(bad).err().expect("invalid path rejected");
            prop_assert_eq!(err.class(), "invalid_path_ref");
            prop_assert!(matches!(err, LinkError::InvalidPathRef { .. }), "expected InvalidPathRef");
        }
    }

    #[test]
    fn prop_path_ref_unicode_exact_vs_nfc_equivalence(
        prefix in arb_segment(),
        suffix in arb_segment(),
    ) {
        let composed_raw = format!("{prefix}/caf\u{00e9}/{suffix}");
        let decomposed_raw = format!("{prefix}/cafe\u{0301}/{suffix}");

        let composed = PathRef::new(&composed_raw).expect("composed path valid");
        let decomposed = PathRef::new(&decomposed_raw).expect("decomposed path valid");

        // Author spelling is preserved verbatim (never normalized at write).
        prop_assert_eq!(composed.as_str(), composed_raw.as_str());
        prop_assert_eq!(decomposed.as_str(), decomposed_raw.as_str());
        prop_assert_ne!(composed.as_str(), decomposed.as_str());

        // Exact comparison distinguishes composed vs decomposed; NFC treats them as equal.
        prop_assert!(!composed.same_target(&decomposed, PathComparison::Exact));
        prop_assert_ne!(
            composed.comparison_key(PathComparison::Exact),
            decomposed.comparison_key(PathComparison::Exact)
        );
        prop_assert!(composed.same_target(&decomposed, PathComparison::Nfc));
        prop_assert_eq!(
            composed.comparison_key(PathComparison::Nfc),
            decomposed.comparison_key(PathComparison::Nfc)
        );
    }

    #[test]
    fn prop_is_valid_relation_shape_and_open_vocabulary_preservation(
        valid_rel in arb_valid_relation(),
        custom_rel in "[A-Z0-9][a-zA-Z0-9 :./]{0,16}",
        target in arb_link_target(),
    ) {
        prop_assert!(is_valid_relation(&valid_rel));
        prop_assert!(!is_valid_relation(""));
        prop_assert!(!is_valid_relation(&custom_rel));

        // Open vocabulary: non-conforming relations are still preserved verbatim on round-trip.
        let link = RelatedLink::new(custom_rel.clone(), target);
        let decoded = RelatedLink::from_value(&link.to_value()).expect("roundtrip custom relation");
        prop_assert_eq!(&decoded, &link);

        let mut view = BTreeMap::new();
        set_view_links(&mut view, std::slice::from_ref(&decoded)).expect("set view links");
        let loaded = view_links(&view).expect("view links");
        prop_assert_eq!(loaded, vec![decoded]);
    }

    #[test]
    fn prop_link_target_and_related_link_cbor_roundtrip_all_four_kinds(
        link in arb_related_link(),
    ) {
        let expected_kind = match &link.target {
            LinkTarget::ContentRef(_) => "content",
            LinkTarget::SnapshotRef(_) => "snapshot",
            LinkTarget::PathRef(_) => "path",
            LinkTarget::LocationRef(_) => "location",
        };
        prop_assert_eq!(link.target.kind(), expected_kind);

        let target_val = link.target.to_value();
        let target_rt = LinkTarget::from_value(&target_val).expect("target roundtrip");
        prop_assert_eq!(&target_rt, &link.target);
        prop_assert_eq!(
            target_rt.canonical_bytes().expect("canonical bytes rt"),
            link.target.canonical_bytes().expect("canonical bytes orig")
        );

        let link_val = link.to_value();
        let link_rt = RelatedLink::from_value(&link_val).expect("link roundtrip");
        prop_assert_eq!(link_rt, link);
    }

    #[test]
    fn prop_canonical_links_order_independence_idempotency_and_view_roundtrip(
        links in proptest::collection::vec(arb_related_link(), 0..=12),
        other_key in "[a-z][a-z0-9_]{1,10}",
        other_val in "[a-zA-Z0-9 ]{0,24}",
    ) {
        prop_assume!(other_key != LINKS_VIEW_KEY);

        let canon = canonical_links(&links).expect("canonicalize links");

        // Idempotent.
        prop_assert_eq!(canonical_links(&canon).expect("idempotent"), canon.clone());

        // Order-independent and duplicate-collapsing.
        let mut reversed_with_dups = links.clone();
        reversed_with_dups.reverse();
        reversed_with_dups.extend(links.iter().cloned());
        prop_assert_eq!(
            canonical_links(&reversed_with_dups).expect("reversed+dups"),
            canon.clone()
        );

        // Strictly ascending by (relation, canonical_bytes).
        for pair in canon.windows(2) {
            let k0 = (&pair[0].relation, pair[0].target.canonical_bytes().expect("bytes 0"));
            let k1 = (&pair[1].relation, pair[1].target.canonical_bytes().expect("bytes 1"));
            prop_assert!(k0 < k1);
        }

        // View round-trip preserves unrelated keys and omits LINKS_VIEW_KEY when empty.
        let mut view = BTreeMap::new();
        view.insert(other_key.clone(), Value::Text(other_val.clone()));
        set_view_links(&mut view, &links).expect("set_view_links");
        prop_assert_eq!(view.get(&other_key), Some(&Value::Text(other_val.clone())));
        prop_assert_eq!(view.contains_key(LINKS_VIEW_KEY), !canon.is_empty());
        prop_assert_eq!(view_links(&view).expect("view_links"), canon);

        // Clearing links removes LINKS_VIEW_KEY cleanly.
        set_view_links(&mut view, &[]).expect("clear links");
        prop_assert!(!view.contains_key(LINKS_VIEW_KEY));
        prop_assert_eq!(view.get(&other_key), Some(&Value::Text(other_val)));
        prop_assert!(view_links(&view).expect("empty view_links").is_empty());
    }

    #[test]
    fn prop_malformed_cbor_unknown_fields_unsupported_kinds_and_dangling_resolution(
        bad_kind in "[a-z][a-z0-9_-]{0,16}",
        extra_field in "[a-z][a-z0-9_]{1,12}",
        links in proptest::collection::vec(arb_related_link(), 1..=8),
        keep_mask in proptest::collection::vec(any::<bool>(), 1..=8),
    ) {
        prop_assume!(!matches!(bad_kind.as_str(), "content" | "snapshot" | "path" | "location"));
        prop_assume!(!matches!(extra_field.as_str(), "relation" | "target"));

        // 1. Unsupported target kind returns UnsupportedTargetKind.
        let bad_target_val = Value::Map(vec![(
            Value::Text("kind".to_owned()),
            Value::Text(bad_kind.clone()),
        )]);
        let kind_err = LinkTarget::from_value(&bad_target_val)
            .err()
            .expect("unsupported kind rejected");
        prop_assert_eq!(kind_err.class(), "unsupported_target_kind");
        prop_assert_eq!(kind_err, LinkError::UnsupportedTargetKind { kind: bad_kind });

        // 2. Extra unknown critical field on RelatedLink map is rejected as CborError::UnknownCriticalField.
        let mut entries = match links[0].to_value() {
            Value::Map(m) => m,
            _ => unreachable!("RelatedLink::to_value always returns a Map"),
        };
        entries.push((Value::Text(extra_field.clone()), Value::Bool(true)));
        let field_err = RelatedLink::from_value(&Value::Map(entries))
            .err()
            .expect("unknown critical field rejected");
        prop_assert_eq!(field_err.class(), "malformed");
        prop_assert_eq!(
            field_err,
            LinkError::Cbor(CborError::UnknownCriticalField { field: extra_field })
        );

        // 3. Non-array LINKS_VIEW_KEY fails with Field error.
        let mut bad_view = BTreeMap::new();
        bad_view.insert(LINKS_VIEW_KEY.to_owned(), Value::Bool(false));
        let view_err = view_links(&bad_view).err().expect("non-array view key rejected");
        prop_assert_eq!(view_err.class(), "malformed");
        prop_assert!(matches!(
            view_err,
            LinkError::Field { field: "related_links", .. }
        ), "expected Field related_links");

        // 4. resolve_link / resolve_links preserve order and target verbatim, distinguishing Dangling.
        let resolved_targets: Vec<LinkTarget> = links
            .iter()
            .enumerate()
            .filter(|(i, _)| keep_mask[i % keep_mask.len()])
            .map(|(_, l)| l.target.clone())
            .collect();
        let outcomes = resolve_links(&links, |t| resolved_targets.contains(t));
        prop_assert_eq!(outcomes.len(), links.len());
        for (link, outcome) in links.iter().zip(outcomes.iter()) {
            let single = resolve_link(link, |t| resolved_targets.contains(t));
            prop_assert_eq!(&single, outcome);
            prop_assert_eq!(outcome.target(), &link.target);
            let should_exist = resolved_targets.contains(&link.target);
            prop_assert_eq!(outcome.is_dangling(), !should_exist);
            if should_exist {
                prop_assert_eq!(
                    outcome,
                    &LinkResolution::Resolved {
                        target: link.target.clone()
                    }
                );
            } else {
                prop_assert_eq!(
                    outcome,
                    &LinkResolution::Dangling {
                        target: link.target.clone()
                    }
                );
            }
        }
    }
}
