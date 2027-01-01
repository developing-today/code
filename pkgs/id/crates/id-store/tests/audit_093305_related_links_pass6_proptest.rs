//! Pass 6 property-based audit tests for `id_store::related_links` (#11419, #9114, #9107, #4405).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_core::canonical_cbor::Value;
use id_store::related_links::{
    LINKS_VIEW_KEY, LinkError, LinkResolution, LinkTarget, MAX_PATH_REF_BYTES, PathComparison,
    PathRef, RelatedLink, canonical_links, is_valid_relation, resolve_link, resolve_links,
    set_view_links, view_links,
};
use proptest::prelude::*;

fn valid_segment_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,12}"
}

fn valid_path_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(valid_segment_strategy(), 1..=4).prop_map(|segs| segs.join("/"))
}

fn relation_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,12}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn path_ref_accepts_valid_relative_paths_and_enforces_cap(
        path in valid_path_strategy(),
        over_by in 1usize..=64,
    ) {
        let parsed = PathRef::new(&path).unwrap();
        prop_assert_eq!(parsed.as_str(), path.as_str());
        prop_assert_eq!(parsed.to_string(), path.as_str());
        prop_assert!(parsed.same_target(&parsed, PathComparison::Exact));
        prop_assert!(parsed.same_target(&parsed, PathComparison::Nfc));

        // Leading slash is always rejected
        let leading = format!("/{path}");
        let err = PathRef::new(&leading).unwrap_err();
        prop_assert_eq!(err.class(), "invalid_path_ref");

        // Over MAX_PATH_REF_BYTES is always ResourceLimit
        let oversized = "a".repeat(MAX_PATH_REF_BYTES + over_by);
        let cap_err = PathRef::new(&oversized).unwrap_err();
        prop_assert_eq!(cap_err.class(), "resource_limit");
        prop_assert_eq!(
            cap_err,
            LinkError::ResourceLimit {
                limit: MAX_PATH_REF_BYTES,
                actual: MAX_PATH_REF_BYTES + over_by,
            }
        );
    }

    #[test]
    fn is_valid_relation_matches_lowercase_ascii_grammar(
        valid_rel in relation_strategy(),
        bad_prefix in "[A-Z0-9_-]",
        tail in "[a-z0-9_-]{0,8}",
    ) {
        prop_assert!(is_valid_relation(&valid_rel));
        let invalid = format!("{bad_prefix}{tail}");
        prop_assert!(!is_valid_relation(&invalid));
    }

    #[test]
    fn canonical_links_permutation_dedup_and_view_roundtrip(
        raw_pairs in prop::collection::vec((relation_strategy(), valid_path_strategy()), 0..=8),
        rotate_by in 0usize..16,
    ) {
        let links: Vec<RelatedLink> = raw_pairs
            .into_iter()
            .map(|(rel, p)| RelatedLink::new(rel, LinkTarget::PathRef(PathRef::new(&p).unwrap())))
            .collect();

        let canon = canonical_links(&links).unwrap();
        // Idempotence
        prop_assert_eq!(canonical_links(&canon).unwrap(), canon.clone());

        // Permutation invariance & duplicate collapse
        if !links.is_empty() {
            let mut permuted = links.clone();
            let shift = rotate_by % permuted.len();
            permuted.rotate_left(shift);
            permuted.push(links[0].clone());
            prop_assert_eq!(canonical_links(&permuted).unwrap(), canon.clone());
        }

        // View write + read round-trip
        let mut view: BTreeMap<String, Value> = BTreeMap::new();
        set_view_links(&mut view, &links).unwrap();
        if canon.is_empty() {
            prop_assert!(!view.contains_key(LINKS_VIEW_KEY));
        } else {
            prop_assert!(view.contains_key(LINKS_VIEW_KEY));
        }
        let read_back = view_links(&view).unwrap();
        prop_assert_eq!(read_back, canon);
    }

    #[test]
    fn resolve_links_preserves_order_and_dangling_targets_verbatim(
        paths in prop::collection::vec(valid_path_strategy(), 0..=8),
        parity_mask in any::<u8>(),
    ) {
        let links: Vec<RelatedLink> = paths
            .into_iter()
            .map(|p| RelatedLink::new("references", LinkTarget::PathRef(PathRef::new(&p).unwrap())))
            .collect();

        let predicate = |target: &LinkTarget| match target {
            LinkTarget::PathRef(p) => (p.as_str().len() % 2 == 0) ^ ((parity_mask & 1) == 1),
            _ => false,
        };

        let results = resolve_links(&links, predicate);
        prop_assert_eq!(results.len(), links.len());
        for (link, res) in links.iter().zip(results.iter()) {
            let single = resolve_link(link, predicate);
            prop_assert_eq!(res, &single);
            prop_assert_eq!(res.target(), &link.target);
            let exists = predicate(&link.target);
            prop_assert_eq!(res.is_dangling(), !exists);
            if exists {
                prop_assert_eq!(
                    res,
                    &LinkResolution::Resolved {
                        target: link.target.clone()
                    }
                );
            } else {
                prop_assert_eq!(
                    res,
                    &LinkResolution::Dangling {
                        target: link.target.clone()
                    }
                );
            }
        }
    }
}

#[test]
fn path_ref_syntax_nfc_policy_and_unsupported_target_kind() {
    // Empty, dot, dot-dot, trailing/double slash all rejected
    for bad in ["", ".", "..", "a/./b", "a/../b", "a//b", "a/"] {
        let err = PathRef::new(bad).unwrap_err();
        assert_eq!(err.class(), "invalid_path_ref");
    }

    // Exact vs NFC comparison without mutating stored spelling
    let composed = PathRef::new("caf\u{00e9}/note.md").unwrap();
    let decomposed = PathRef::new("cafe\u{0301}/note.md").unwrap();
    assert_eq!(composed.as_str(), "caf\u{00e9}/note.md");
    assert_eq!(decomposed.as_str(), "cafe\u{0301}/note.md");
    assert!(!composed.same_target(&decomposed, PathComparison::Exact));
    assert!(composed.same_target(&decomposed, PathComparison::Nfc));

    // Unsupported target kind rejected at CBOR boundary
    let foreign_target = Value::Map(vec![
        (
            Value::Text("kind".to_owned()),
            Value::Text("url".to_owned()),
        ),
        (
            Value::Text("url".to_owned()),
            Value::Text("https://example.invalid".to_owned()),
        ),
    ]);
    let err = LinkTarget::from_value(&foreign_target).unwrap_err();
    assert_eq!(err.class(), "unsupported_target_kind");
    assert_eq!(
        err,
        LinkError::UnsupportedTargetKind {
            kind: "url".to_owned()
        }
    );
}
