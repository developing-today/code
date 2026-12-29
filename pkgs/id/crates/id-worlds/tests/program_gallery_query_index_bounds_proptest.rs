//! Property-based tests for [`id_worlds::program_gallery`] `SearchIndex` query
//! byte-length bounds, unverified record rejection, and empty-index invariants.
//!
//! Refs #20785.

use id_worlds::program_bundle::BundleRecord;
use id_worlds::program_gallery::{
    MAX_QUERY_BYTES, MAX_SEARCH_RESULTS, SearchError, SearchIndex, SearchQuery,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn search_index_enforces_query_byte_cap_and_result_limit(
        text in "[a-zA-Z0-9 _-]{0,512}",
        extra_len in 1usize..=64usize,
        category in prop::option::of("[a-z0-9_-]{1,24}"),
        limit in prop::option::of(0usize..=500usize),
    ) {
        let index = SearchIndex::default();
        prop_assert!(index.is_empty());
        prop_assert_eq!(index.len(), 0);

        let valid_query = SearchQuery {
            text,
            category: category.clone(),
            limit,
        };
        match index.search(&valid_query) {
            Ok(results) => {
                prop_assert!(results.len() <= MAX_SEARCH_RESULTS);
                prop_assert!(results.is_empty());
            }
            Err(err) => prop_assert!(false, "bounded query unexpectedly failed: {err}"),
        }

        let too_long = "q".repeat(MAX_QUERY_BYTES + extra_len);
        let over_query = SearchQuery {
            text: too_long.clone(),
            category,
            limit,
        };
        prop_assert_eq!(
            index.search(&over_query),
            Err(SearchError::QueryTooLong(too_long.len()))
        );
    }

    #[test]
    fn search_index_rejects_unverified_records_and_safe_removes(
        manifest in "[a-zA-Z0-9{}\":, _-]{0,128}",
        bundle_signature in "[a-f0-9]{0,64}",
        release_proof in prop::option::of("[a-f0-9]{0,64}"),
        remove_hash in "[a-f0-9]{0,64}",
    ) {
        let forged = BundleRecord {
            manifest,
            bundle_signature,
            release_proof_signature: release_proof,
        };
        let mut index = SearchIndex::default();
        prop_assert!(!index.insert(forged.clone()));
        prop_assert!(index.is_empty());
        prop_assert_eq!(index.len(), 0);

        let rebuilt = SearchIndex::rebuild([forged]);
        prop_assert!(rebuilt.is_empty());

        index.remove(&remove_hash);
        prop_assert!(index.is_empty());
    }
}
