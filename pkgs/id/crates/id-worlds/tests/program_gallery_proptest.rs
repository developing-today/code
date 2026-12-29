//! Property-based tests for `id_worlds::program_gallery` (`SearchIndex`, `SearchQuery`, `Gallery`).

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{BundleRecord, ProgramSpec, export};
use id_worlds::program_gallery::{
    Gallery, MAX_QUERY_BYTES, MAX_SEARCH_RESULTS, SearchError, SearchIndex, SearchQuery,
};
use id_worlds::program_registry::{AdmitAll, ListQuery, Registry};
use proptest::prelude::*;

fn test_signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_bundle_bytes(
    seed: u8,
    name: &str,
    version: u64,
    description: Option<&str>,
    categories: &[&str],
    payload: Vec<u8>,
) -> Result<(Vec<u8>, BundleRecord), TestCaseError> {
    let key = test_signing_key(seed);
    let spec = ProgramSpec {
        name,
        version,
        licence: Some("MIT"),
        description,
        categories,
        http_fetch_sources: &[],
        level: None,
    };
    let bundle = export(payload, spec, &key)
        .map_err(|err| TestCaseError::fail(format!("export failed: {err}")))?;
    let record = bundle.record();
    Ok((bundle.to_bytes(), record))
}

proptest! {
    #[test]
    fn query_over_max_bytes_is_rejected(extra in 1usize..=64) {
        let index = SearchIndex::default();
        let over = "a".repeat(MAX_QUERY_BYTES + extra);
        let res = index.search(&SearchQuery {
            text: over.clone(),
            category: None,
            limit: None,
        });
        prop_assert_eq!(res, Err(SearchError::QueryTooLong(over.len())));

        let at_limit = "a".repeat(MAX_QUERY_BYTES);
        let ok = index.search(&SearchQuery {
            text: at_limit,
            category: None,
            limit: None,
        });
        prop_assert!(ok.is_ok());
    }

    #[test]
    fn search_respects_limit_and_caps_at_max_results(
        count in 1usize..=12,
        req_limit in prop::option::of(0usize..=(MAX_SEARCH_RESULTS + 20)),
    ) {
        let mut index = SearchIndex::default();
        for i in 0..count {
            let name = format!("app-{i}");
            let payload = format!("payload-{i}").into_bytes();
            let (_, record) = make_bundle_bytes(1, &name, i as u64 + 1, Some("common desc"), &["tools"], payload)?;
            prop_assert!(index.insert(record));
        }
        prop_assert_eq!(index.len(), count);
        prop_assert!(!index.is_empty());

        let results = index
            .search(&SearchQuery {
                text: "common".to_owned(),
                category: None,
                limit: req_limit,
            })
            .map_err(|err| TestCaseError::fail(format!("search failed: {err}")))?;

        let expected = req_limit
            .unwrap_or(MAX_SEARCH_RESULTS)
            .min(MAX_SEARCH_RESULTS)
            .min(count);
        prop_assert_eq!(results.len(), expected);
    }

    #[test]
    fn insert_rejects_tampered_records_and_deduplicates_by_hash(
        seed in 1u8..=250,
        version in 1u64..=1000,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let (_, record) = make_bundle_bytes(seed, "dedup-app", version, Some("hello world"), &["games"], payload)?;
        let manifest = record
            .verify()
            .map_err(|err| TestCaseError::fail(format!("verify failed: {err}")))?;

        let mut tampered = record.clone();
        tampered.bundle_signature = "00".repeat(64);

        let mut index = SearchIndex::default();
        prop_assert!(!index.insert(tampered));
        prop_assert!(index.is_empty());

        prop_assert!(index.insert(record.clone()));
        prop_assert!(index.insert(record));
        prop_assert_eq!(index.len(), 1);

        index.remove(&manifest.content_hash);
        prop_assert!(index.is_empty());
    }

    #[test]
    fn category_filter_and_case_insensitive_text_match(
        seed in 1u8..=200,
        payload_a in prop::collection::vec(any::<u8>(), 1..32),
        payload_b in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        prop_assume!(payload_a != payload_b);
        let (_, rec_a) = make_bundle_bytes(seed, "SolarAtlas", 1, Some("Star Charts"), &["science"], payload_a)?;
        let (_, rec_b) = make_bundle_bytes(seed, "PixelForge", 1, Some("Sprite Editor"), &["art"], payload_b)?;

        let index = SearchIndex::rebuild([rec_a.clone(), rec_b]);
        let hits = index
            .search(&SearchQuery {
                text: "SOLARATLAS star".to_owned(),
                category: Some("science".to_owned()),
                limit: None,
            })
            .map_err(|err| TestCaseError::fail(format!("search failed: {err}")))?;
        prop_assert_eq!(hits, vec![rec_a]);

        let miss = index
            .search(&SearchQuery {
                text: "solaratlas".to_owned(),
                category: Some("art".to_owned()),
                limit: None,
            })
            .map_err(|err| TestCaseError::fail(format!("search failed: {err}")))?;
        prop_assert!(miss.is_empty());
    }

    #[test]
    fn rank_prefers_exact_name_and_newer_versions(
        v_low in 1u64..500,
        v_delta in 1u64..500,
    ) {
        let v_high = v_low + v_delta;
        let (_, older) = make_bundle_bytes(2, "beacon", v_low, Some("beacon tool"), &["net"], b"payload-old".to_vec())?;
        let (_, newer) = make_bundle_bytes(2, "beacon", v_high, Some("beacon tool"), &["net"], b"payload-new".to_vec())?;
        let (_, desc_only) = make_bundle_bytes(2, "helper", v_high + 10, Some("mentions beacon"), &["net"], b"payload-desc".to_vec())?;

        let index = SearchIndex::rebuild([desc_only.clone(), older.clone(), newer.clone()]);
        let hits = index
            .search(&SearchQuery {
                text: "beacon".to_owned(),
                category: None,
                limit: None,
            })
            .map_err(|err| TestCaseError::fail(format!("search failed: {err}")))?;

        prop_assert_eq!(hits.len(), 3);
        prop_assert_eq!(&hits[0], &newer);
        prop_assert_eq!(&hits[1], &older);
        prop_assert_eq!(&hits[2], &desc_only);
    }

    #[test]
    fn gallery_publish_list_search_and_rebuild_stay_in_sync(
        seed in 1u8..=200,
        version in 1u64..=100,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let (bytes, expected_record) = make_bundle_bytes(
            seed,
            "sync-probe",
            version,
            Some("gallery invariant test"),
            &["utilities"],
            payload,
        )?;
        let expected_manifest = expected_record
            .verify()
            .map_err(|err| TestCaseError::fail(format!("verify failed: {err}")))?;

        let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
        let published = gallery
            .publish(&bytes)
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;
        prop_assert_eq!(&published, &expected_record);
        prop_assert!(gallery.lists(&expected_manifest.content_hash));
        prop_assert_eq!(gallery.fetch(&expected_manifest.content_hash), Some(bytes));
        prop_assert_eq!(gallery.index().len(), 1);
        prop_assert_eq!(gallery.list(&ListQuery::default()).len(), 1);

        gallery.rebuild_index();
        prop_assert_eq!(gallery.index().len(), 1);
        let hits = gallery
            .search(&SearchQuery {
                text: "sync-probe".to_owned(),
                category: Some("utilities".to_owned()),
                limit: Some(5),
            })
            .map_err(|err| TestCaseError::fail(format!("search failed: {err}")))?;
        prop_assert_eq!(hits, vec![expected_record]);
    }
}
