//! Property-based edge-case tests for [`id_worlds::program_gallery`].
//!
//! Exercises `SearchIndex` query length bounds, unverified-record rejection and
//! deduplication, deterministic ranking (exact name > category > newest version),
//! case-insensitive word matching and category filtering, result limit capping,
//! and `Gallery::publish` / `rebuild_index` parity.

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramBundle, ProgramSpec, export};
use id_worlds::program_gallery::{
    Gallery, MAX_QUERY_BYTES, MAX_SEARCH_RESULTS, SearchError, SearchIndex, SearchQuery,
};
use id_worlds::program_registry::{AdmitAll, Registry};
use proptest::prelude::*;

fn make_bundle(
    author: &SigningKey,
    name: &str,
    version: u64,
    description: &str,
    categories: &[&str],
) -> Result<ProgramBundle, TestCaseError> {
    export(
        format!("{name}-v{version}-{description}").into_bytes(),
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
    .map_err(|err| TestCaseError::fail(format!("export failed: {err}")))
}

fn flip_first_hex_nibble(hex: &str) -> String {
    let mut chars = hex.chars();
    let Some(first) = chars.next() else {
        return "0".to_owned();
    };
    let flipped = if first == '0' { '1' } else { '0' };
    let mut out = String::with_capacity(hex.len());
    out.push(flipped);
    out.push_str(chars.as_str());
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn search_enforces_max_query_bytes_boundary(
        overshoot in 1usize..=64,
    ) {
        let index = SearchIndex::default();

        let exact = SearchQuery {
            text: "a".repeat(MAX_QUERY_BYTES),
            ..SearchQuery::default()
        };
        prop_assert_eq!(index.search(&exact), Ok(Vec::new()));

        let too_long_len = MAX_QUERY_BYTES + overshoot;
        let too_long = SearchQuery {
            text: "a".repeat(too_long_len),
            ..SearchQuery::default()
        };
        let err = index.search(&too_long);
        prop_assert_eq!(err, Err(SearchError::QueryTooLong(too_long_len)));
        prop_assert_eq!(
            SearchError::QueryTooLong(too_long_len).to_string(),
            format!("the query is {too_long_len} bytes; the limit is {MAX_QUERY_BYTES}")
        );
    }

    #[test]
    fn search_index_rejects_tampered_records_and_deduplicates_insert_remove(
        seed in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9-]{1,12}",
        version in 1u64..=100,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let bundle = make_bundle(&key, &name, version, "desc", &["arcade"])?;
        let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
        let record = gallery
            .publish(&bundle.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;
        let manifest = record
            .verify()
            .map_err(|err| TestCaseError::fail(format!("verify failed: {err}")))?;

        let mut index = SearchIndex::default();
        prop_assert!(index.is_empty());

        let mut tampered = record.clone();
        tampered.bundle_signature = flip_first_hex_nibble(&tampered.bundle_signature);
        prop_assert!(!index.insert(tampered));
        prop_assert!(index.is_empty());

        prop_assert!(index.insert(record.clone()));
        prop_assert_eq!(index.len(), 1);
        prop_assert!(index.insert(record));
        prop_assert_eq!(index.len(), 1);

        index.remove(&manifest.content_hash);
        prop_assert!(index.is_empty());
    }

    #[test]
    fn search_ranks_exact_name_then_category_then_newest_version(
        seed in any::<[u8; 32]>(),
        term in "[a-z]{4,10}",
        v_low in 1u64..=50,
        v_delta in 1u64..=50,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let v_high = v_low + v_delta;

        let b_exact_low = make_bundle(&key, &term, v_low, "plain", &["other"])?;
        let b_exact_high = make_bundle(&key, &term, v_high, "plain", &["other"])?;
        let b_cat = make_bundle(&key, &format!("alt-{term}"), v_high + 10, "plain", &[&term])?;
        let b_desc = make_bundle(
            &key,
            "unrelated-prog",
            v_high + 20,
            &format!("mentions {term} here"),
            &["other"],
        )?;

        let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
        for b in [&b_desc, &b_exact_low, &b_cat, &b_exact_high] {
            gallery
                .publish(&b.to_bytes())
                .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;
        }

        let results = gallery
            .index()
            .search(&SearchQuery {
                text: term.clone(),
                ..SearchQuery::default()
            })
            .map_err(|err| TestCaseError::fail(format!("search failed: {err}")))?;

        let mut ordered = Vec::with_capacity(results.len());
        for rec in &results {
            let m = rec
                .verify()
                .map_err(|err| TestCaseError::fail(format!("verify failed: {err}")))?;
            ordered.push((m.name, m.version));
        }

        prop_assert_eq!(
            ordered,
            vec![
                (term.clone(), v_high),
                (term.clone(), v_low),
                (format!("alt-{term}"), v_high + 10),
                ("unrelated-prog".to_owned(), v_high + 20),
            ]
        );
    }

    #[test]
    fn search_category_filter_and_case_insensitive_punctuation_matching(
        seed in any::<[u8; 32]>(),
        name in "[a-z]{3,10}",
        cat_a in "[a-z]{3,8}",
        cat_b in "[a-z]{3,8}",
    ) {
        prop_assume!(cat_a != cat_b);
        let key = SigningKey::from_bytes(&seed);
        let b1 = make_bundle(&key, &name, 1, "hello world", &[&cat_a])?;
        let b2 = make_bundle(&key, &format!("{name}-two"), 2, "hello world", &[&cat_b])?;

        let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
        gallery
            .publish(&b1.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("publish b1 failed: {err}")))?;
        gallery
            .publish(&b2.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("publish b2 failed: {err}")))?;

        let upper_punct = format!("  {}!!! ", name.to_uppercase());
        let res_lower = gallery
            .index()
            .search(&SearchQuery {
                text: name.clone(),
                category: Some(cat_a.clone()),
                limit: None,
            })
            .map_err(|err| TestCaseError::fail(format!("search lower failed: {err}")))?;
        let res_upper = gallery
            .index()
            .search(&SearchQuery {
                text: upper_punct,
                category: Some(cat_a),
                limit: None,
            })
            .map_err(|err| TestCaseError::fail(format!("search upper failed: {err}")))?;

        prop_assert_eq!(res_lower.len(), 1);
        prop_assert_eq!(res_lower, res_upper);
    }

    #[test]
    fn search_limit_is_respected_and_capped_at_max_search_results(
        seed in any::<[u8; 32]>(),
        count in 1usize..=6,
        req_limit in prop_oneof![
            Just(None),
            (0usize..=8).prop_map(Some),
            Just(Some(MAX_SEARCH_RESULTS + 50)),
        ],
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
        for v in 1..=count {
            let ver = u64::try_from(v).unwrap_or(1);
            let b = make_bundle(&key, "item", ver, "shared token", &["tools"])?;
            gallery
                .publish(&b.to_bytes())
                .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;
        }

        let res = gallery
            .index()
            .search(&SearchQuery {
                text: "shared".to_owned(),
                category: None,
                limit: req_limit,
            })
            .map_err(|err| TestCaseError::fail(format!("search failed: {err}")))?;

        let cap = req_limit
            .unwrap_or(MAX_SEARCH_RESULTS)
            .min(MAX_SEARCH_RESULTS);
        prop_assert_eq!(res.len(), count.min(cap));
    }

    #[test]
    fn gallery_rebuild_index_preserves_published_records(
        seed in any::<[u8; 32]>(),
        names in proptest::collection::btree_set("[a-z]{3,10}", 1..=6),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
        for name in &names {
            let b = make_bundle(&key, name, 1, "gallery item", &["puzzle"])?;
            gallery
                .publish(&b.to_bytes())
                .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;
        }

        prop_assert_eq!(gallery.index().len(), names.len());
        let before = gallery
            .index()
            .search(&SearchQuery::default())
            .map_err(|err| TestCaseError::fail(format!("search before failed: {err}")))?;

        gallery.rebuild_index();

        let after = gallery
            .index()
            .search(&SearchQuery::default())
            .map_err(|err| TestCaseError::fail(format!("search after failed: {err}")))?;
        prop_assert_eq!(gallery.index().len(), names.len());
        prop_assert_eq!(before, after);
    }
}
