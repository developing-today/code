//! Property-based tests for `program_gallery` (`Refs #20785`).
//!
//! Covers `SearchIndex` query-length enforcement, result limit capping,
//! rebuild vs. incremental insert/remove equivalence, category filtering,
//! and `Gallery` publish/fetch/search/exact-name ranking invariants.

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramBundle, ProgramSpec, export};
use id_worlds::program_gallery::{
    Gallery, MAX_QUERY_BYTES, MAX_SEARCH_RESULTS, SearchError, SearchIndex, SearchQuery,
};
use id_worlds::program_registry::{AdmitAll, Registry};
use proptest::prelude::*;

fn build_bundle(
    key_byte: u8,
    name: &str,
    version: u64,
    description: &str,
    categories: &[&str],
) -> Result<ProgramBundle, String> {
    let key = SigningKey::from_bytes(&[key_byte; 32]);
    export(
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
        &key,
    )
    .map_err(|err| format!("export failed: {err}"))
}

proptest! {
    #[test]
    fn search_query_rejects_oversized_text_and_respects_limit_cap(
        extra_bytes in 1_usize..64_usize,
        limit in prop::option::of(0_usize..250_usize),
    ) {
        let index = SearchIndex::default();
        let too_long = "a".repeat(MAX_QUERY_BYTES.saturating_add(extra_bytes));
        let err = index.search(&SearchQuery {
            text: too_long.clone(),
            category: None,
            limit,
        });
        prop_assert_eq!(err, Err(SearchError::QueryTooLong(too_long.len())));

        let max_valid = "a".repeat(MAX_QUERY_BYTES);
        let ok = match index.search(&SearchQuery {
            text: max_valid,
            category: None,
            limit,
        }) {
            Ok(hits) => hits,
            Err(e) => return Err(TestCaseError::fail(format!("unexpected search error: {e}"))),
        };
        let cap = limit.unwrap_or(MAX_SEARCH_RESULTS).min(MAX_SEARCH_RESULTS);
        prop_assert!(ok.len() <= cap);
    }

    #[test]
    fn search_index_rebuild_equals_incremental_insert_and_remove(
        specs in prop::collection::vec(
            (1_u8..5_u8, "[a-z]{3,8}", 1_u64..10_u64, prop::sample::select(vec!["board", "arcade", "puzzle"])),
            1..8,
        ),
        query_cat in prop::option::of(prop::sample::select(vec!["board", "arcade", "puzzle"])),
        limit in prop::option::of(0_usize..12_usize),
    ) {
        let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
        let mut records = Vec::new();
        for (key_byte, name, version, cat) in &specs {
            let bundle = match build_bundle(*key_byte, name, *version, "test description", &[*cat]) {
                Ok(b) => b,
                Err(msg) => return Err(TestCaseError::fail(msg)),
            };
            if let Ok(rec) = gallery.publish(&bundle.to_bytes()) {
                records.push(rec);
            }
        }
        prop_assume!(!records.is_empty());

        let rebuilt = SearchIndex::rebuild(records.clone());
        let mut incremental = SearchIndex::default();
        for rec in &records {
            prop_assert!(incremental.insert(rec.clone()));
        }
        prop_assert_eq!(rebuilt.len(), incremental.len());
        prop_assert!(!rebuilt.is_empty());

        let query = SearchQuery {
            text: String::new(),
            category: query_cat.map(str::to_owned),
            limit,
        };
        let hits_rebuilt = match rebuilt.search(&query) {
            Ok(h) => h,
            Err(e) => return Err(TestCaseError::fail(format!("rebuilt search error: {e}"))),
        };
        let hits_inc = match incremental.search(&query) {
            Ok(h) => h,
            Err(e) => return Err(TestCaseError::fail(format!("incremental search error: {e}"))),
        };
        prop_assert_eq!(hits_rebuilt.len(), hits_inc.len());

        let cap = limit.unwrap_or(MAX_SEARCH_RESULTS).min(MAX_SEARCH_RESULTS);
        prop_assert!(hits_rebuilt.len() <= cap);

        for rec in &hits_rebuilt {
            let manifest = match rec.verify() {
                Ok(m) => m,
                Err(e) => return Err(TestCaseError::fail(format!("verify failed: {e}"))),
            };
            if let Some(wanted) = &query.category {
                prop_assert!(manifest.categories.contains(wanted));
            }
        }

        // Removing a record by content hash drops it from the index.
        let first_manifest = match records[0].verify() {
            Ok(m) => m,
            Err(e) => return Err(TestCaseError::fail(format!("verify failed: {e}"))),
        };
        let before_len = incremental.len();
        incremental.remove(&first_manifest.content_hash);
        prop_assert_eq!(incremental.len(), before_len.saturating_sub(1));
    }

    #[test]
    fn gallery_publish_fetch_rebuild_and_exact_name_ranking(
        base_name in "[a-z]{4,8}",
        suffix in "[a-z]{2,5}",
        version in 1_u64..20_u64,
    ) {
        let extended_name = format!("{base_name}-{suffix}");
        let exact_bundle = match build_bundle(1, &base_name, version, "core game", &["arcade"]) {
            Ok(b) => b,
            Err(msg) => return Err(TestCaseError::fail(msg)),
        };
        let extended_bundle = match build_bundle(2, &extended_name, version, "variant game", &["arcade"]) {
            Ok(b) => b,
            Err(msg) => return Err(TestCaseError::fail(msg)),
        };

        let exact_bytes = exact_bundle.to_bytes();
        let extended_bytes = extended_bundle.to_bytes();

        let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
        let exact_rec = match gallery.publish(&exact_bytes) {
            Ok(r) => r,
            Err(e) => return Err(TestCaseError::fail(format!("publish exact failed: {e}"))),
        };
        let extended_rec = match gallery.publish(&extended_bytes) {
            Ok(r) => r,
            Err(e) => return Err(TestCaseError::fail(format!("publish extended failed: {e}"))),
        };

        let exact_manifest = match exact_rec.verify() {
            Ok(m) => m,
            Err(e) => return Err(TestCaseError::fail(format!("verify exact failed: {e}"))),
        };
        let extended_manifest = match extended_rec.verify() {
            Ok(m) => m,
            Err(e) => return Err(TestCaseError::fail(format!("verify extended failed: {e}"))),
        };

        prop_assert!(gallery.lists(&exact_manifest.content_hash));
        prop_assert!(gallery.lists(&extended_manifest.content_hash));
        prop_assert_eq!(gallery.fetch(&exact_manifest.content_hash), Some(exact_bytes));
        prop_assert_eq!(gallery.fetch(&extended_manifest.content_hash), Some(extended_bytes));

        let query = SearchQuery {
            text: base_name.clone(),
            category: Some("arcade".to_owned()),
            limit: None,
        };
        let hits_before = match gallery.search(&query) {
            Ok(h) => h,
            Err(e) => return Err(TestCaseError::fail(format!("search before rebuild failed: {e}"))),
        };
        prop_assert_eq!(hits_before.len(), 2);

        let top_manifest = match hits_before[0].verify() {
            Ok(m) => m,
            Err(e) => return Err(TestCaseError::fail(format!("verify top failed: {e}"))),
        };
        prop_assert_eq!(top_manifest.name, base_name);

        gallery.rebuild_index();
        let hits_after = match gallery.search(&query) {
            Ok(h) => h,
            Err(e) => return Err(TestCaseError::fail(format!("search after rebuild failed: {e}"))),
        };
        prop_assert_eq!(hits_before.len(), hits_after.len());
    }
}
