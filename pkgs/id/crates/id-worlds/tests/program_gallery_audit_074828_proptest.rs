//! Additive property-based audit tests for `id_worlds::program_gallery`
//! (batch `20261228-074828`, `Refs #20785`).
//!
//! Covers:
//! 1. `SearchIndex::search` query byte-length boundary (`MAX_QUERY_BYTES` vs
//!    `MAX_QUERY_BYTES + 1` -> `SearchError::QueryTooLong`) and result limit
//!    clamping (`Some(0)`, `Some(k)`, and `MAX_SEARCH_RESULTS`).
//! 2. `SearchIndex::rebuild` insertion-order invariance and `SearchIndex::remove`
//!    exact deletion + idempotence.
//! 3. Deterministic G3 search ranking: exact-name match > category match >
//!    description match, and newer version before older version within a tier.

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{BundleRecord, ProgramSpec, export};
use id_worlds::program_gallery::{
    Gallery, MAX_QUERY_BYTES, MAX_SEARCH_RESULTS, SearchError, SearchIndex, SearchQuery,
};
use id_worlds::program_registry::{AdmitAll, Registry};
use proptest::prelude::*;

fn publish_one(
    gallery: &mut Gallery,
    author: &SigningKey,
    name: &str,
    version: u64,
    description: &str,
    categories: &[&str],
) -> Result<BundleRecord, String> {
    let bundle = export(
        format!("{name}-v{version}-payload").into_bytes(),
        ProgramSpec {
            name,
            version,
            licence: None,
            description: Some(description),
            categories,
            http_fetch_sources: &[],
            level: None,
        },
        author,
    )
    .map_err(|e| format!("export failed: {e}"))?;
    gallery
        .publish(&bundle.to_bytes())
        .map_err(|e| format!("publish failed: {e}"))
}

proptest! {
    #[test]
    fn search_index_query_length_boundary_and_limit_capping(
        extra_bytes in 1usize..=64usize,
        requested_limit in 0usize..=10usize,
    ) {
        let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
        let key = SigningKey::from_bytes(&[11u8; 32]);
        for v in 1u64..=5u64 {
            if let Err(e) = publish_one(
                &mut gallery,
                &key,
                "alpha-tool",
                v,
                "deterministic search audit program",
                &["utility"],
            ) {
                return Err(TestCaseError::fail(e));
            }
        }

        // Exact MAX_QUERY_BYTES must succeed.
        let at_limit = SearchQuery {
            text: "a".repeat(MAX_QUERY_BYTES),
            category: None,
            limit: None,
        };
        prop_assert!(gallery.index().search(&at_limit).is_ok());

        // MAX_QUERY_BYTES + extra_bytes must return QueryTooLong(len).
        let over_len = MAX_QUERY_BYTES.saturating_add(extra_bytes);
        let too_long = SearchQuery {
            text: "a".repeat(over_len),
            category: None,
            limit: None,
        };
        prop_assert_eq!(
            gallery.index().search(&too_long),
            Err(SearchError::QueryTooLong(over_len))
        );

        // Limit capping respected for 0..=10 and usize::MAX.
        let Ok(bounded) = gallery.index().search(&SearchQuery {
            text: String::new(),
            category: None,
            limit: Some(requested_limit),
        }) else {
            return Err(TestCaseError::fail("bounded search failed"));
        };
        prop_assert_eq!(bounded.len(), requested_limit.min(5).min(MAX_SEARCH_RESULTS));

        let Ok(huge_limit) = gallery.index().search(&SearchQuery {
            text: String::new(),
            category: None,
            limit: Some(usize::MAX),
        }) else {
            return Err(TestCaseError::fail("huge_limit search failed"));
        };
        prop_assert_eq!(huge_limit.len(), 5);
    }

    #[test]
    fn search_index_rebuild_order_invariance_and_remove_idempotence(
        seed_a in 1u8..=50u8,
        seed_b in 51u8..=100u8,
        count in 2u64..=6u64,
    ) {
        let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
        let key_a = SigningKey::from_bytes(&[seed_a; 32]);
        let key_b = SigningKey::from_bytes(&[seed_b; 32]);

        let mut records = Vec::new();
        for v in 1u64..=count {
            let key = if v % 2 == 0 { &key_a } else { &key_b };
            let name = format!("prog-{v}");
            let Ok(rec) = publish_one(
                &mut gallery,
                key,
                &name,
                v,
                "order invariance test",
                &["tools"],
            ) else {
                return Err(TestCaseError::fail("publish failed"));
            };
            records.push(rec);
        }

        let idx_fwd = SearchIndex::rebuild(records.clone());
        let mut rev_records = records.clone();
        rev_records.reverse();
        let mut idx_rev = SearchIndex::rebuild(rev_records);

        prop_assert_eq!(idx_fwd.len(), records.len());
        prop_assert_eq!(idx_rev.len(), records.len());

        let q = SearchQuery::default();
        let Ok(res_fwd) = idx_fwd.search(&q) else {
            return Err(TestCaseError::fail("fwd search failed"));
        };
        let Ok(res_rev) = idx_rev.search(&q) else {
            return Err(TestCaseError::fail("rev search failed"));
        };
        prop_assert_eq!(res_fwd, res_rev);

        // Removing the first record drops len by 1 and is idempotent.
        let Ok(first_manifest) = records[0].verify() else {
            return Err(TestCaseError::fail("verify failed"));
        };
        let target_hash = first_manifest.content_hash;
        idx_rev.remove(&target_hash);
        prop_assert_eq!(idx_rev.len(), records.len().saturating_sub(1));
        idx_rev.remove(&target_hash);
        prop_assert_eq!(idx_rev.len(), records.len().saturating_sub(1));
    }

    #[test]
    fn search_ranking_prioritizes_exact_name_then_category_then_newest_version(
        term in "[a-z]{4,8}",
        v_low in 1u64..=5u64,
        v_gap in 1u64..=5u64,
    ) {
        let v_high = v_low.saturating_add(v_gap);
        let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
        let key = SigningKey::from_bytes(&[23u8; 32]);

        // Tier 1: exact name match (older + newer version)
        if let Err(e) = publish_one(&mut gallery, &key, &term, v_low, "older exact", &["misc"]) {
            return Err(TestCaseError::fail(e));
        }
        if let Err(e) = publish_one(&mut gallery, &key, &term, v_high, "newer exact", &["misc"]) {
            return Err(TestCaseError::fail(e));
        }
        // Tier 2: category match (not exact name)
        let cat_prog = format!("{term}-helper");
        if let Err(e) = publish_one(&mut gallery, &key, &cat_prog, v_high.saturating_add(10), "cat match", &[&term]) {
            return Err(TestCaseError::fail(e));
        }
        // Tier 3: description-only match
        let desc_prog = "zzz-other".to_owned();
        let desc_text = format!("mentions {term} in body");
        if let Err(e) = publish_one(&mut gallery, &key, &desc_prog, v_high.saturating_add(20), &desc_text, &["misc"]) {
            return Err(TestCaseError::fail(e));
        }

        let Ok(hits) = gallery.index().search(&SearchQuery {
            text: term.clone(),
            category: None,
            limit: None,
        }) else {
            return Err(TestCaseError::fail("search failed"));
        };
        prop_assert_eq!(hits.len(), 4);

        let mut summary = Vec::new();
        for rec in &hits {
            let Ok(m) = rec.verify() else {
                return Err(TestCaseError::fail("verify failed"));
            };
            summary.push((m.name, m.version));
        }

        // Exact name (newest first), then category match, then description-only match.
        prop_assert_eq!(summary[0].clone(), (term.clone(), v_high));
        prop_assert_eq!(summary[1].clone(), (term, v_low));
        prop_assert_eq!(summary[2].0.clone(), cat_prog);
        prop_assert_eq!(summary[3].0.clone(), desc_prog);
    }
}
