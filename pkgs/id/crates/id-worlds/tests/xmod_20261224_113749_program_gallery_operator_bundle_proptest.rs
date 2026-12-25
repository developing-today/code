//! Cross-module property-based tests for `program_gallery`,
//! `program_gallery_operator`, and `program_bundle` (`id-worlds` audit batch
//! `20261224-113749`).

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{
    BUNDLE_MAGIC, ProgramBundle, ProgramSpec, export, is_portable_category,
    release_manifest_identity,
};
use id_worlds::program_gallery::{Gallery, MAX_QUERY_BYTES, SearchError, SearchIndex, SearchQuery};
use id_worlds::program_gallery_operator::{
    OperatorError, OperatorOverlay, SignedCollection, check_author_key,
};
use id_worlds::program_registry::{AdmitAll, Registry};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `ProgramBundle` export/encode/decode preserves payload, identity, and
    /// `BundleRecord` verification, and `release_manifest_identity` is deterministic.
    #[test]
    fn prop_program_bundle_roundtrip_and_category_rules(
        author_secret in prop::array::uniform32(any::<u8>()),
        prog_name in "[a-z][a-z0-9-]{2,14}",
        category in "[a-z][a-z0-9-]{2,12}",
        version in 1u64..=100u64,
        payload in prop::collection::vec(any::<u8>(), 1..=96),
    ) {
        prop_assert!(is_portable_category(&category));
        prop_assert!(!is_portable_category("INVALID_CAT"));

        let author = SigningKey::from_bytes(&author_secret);
        let cats = [category.as_str()];
        let spec = ProgramSpec {
            name: &prog_name,
            version,
            licence: Some("Apache-2.0"),
            description: Some("bundle roundtrip test"),
            categories: &cats,
            http_fetch_sources: &[],
            level: None,
        };
        let bundle = export(payload.clone(), spec, &author)
            .map_err(|err| TestCaseError::fail(format!("export failed: {err}")))?;
        let encoded = bundle.to_bytes();
        prop_assert!(encoded.starts_with(BUNDLE_MAGIC));

        let decoded = ProgramBundle::decode(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;
        prop_assert_eq!(decoded.payload(), payload.as_slice());
        prop_assert_eq!(decoded.identity(), bundle.identity());

        let record = decoded.record();
        prop_assert!(record.describes(&decoded));
        let verified_manifest = record
            .verify()
            .map_err(|err| TestCaseError::fail(format!("record verify failed: {err}")))?;
        prop_assert_eq!(verified_manifest.name, prog_name);
        prop_assert_eq!(verified_manifest.version, version);

        let id_a = release_manifest_identity(&record.manifest);
        let id_b = release_manifest_identity(&record.manifest);
        prop_assert_eq!(id_a, id_b);
    }

    /// `Gallery`, `SearchIndex`, and `SignedCollection` preserve publish/search
    /// visibility, enforce `MAX_QUERY_BYTES`, verify operator-signed featured
    /// collections, and reject tampered collection signatures.
    #[test]
    fn prop_gallery_search_and_signed_operator_collections(
        author_secret in prop::array::uniform32(any::<u8>()),
        operator_secret in prop::array::uniform32(any::<u8>()),
        prog_name in "[a-z][a-z0-9-]{2,14}",
        coll_name in "[a-z][a-z0-9-]{2,14}",
        revision in 1u64..=100u64,
        payload in prop::collection::vec(any::<u8>(), 1..=48),
    ) {
        let author = SigningKey::from_bytes(&author_secret);
        let operator = SigningKey::from_bytes(&operator_secret);
        let spec = ProgramSpec {
            name: &prog_name,
            version: 1,
            licence: Some("MIT"),
            description: Some("gallery searchable widget"),
            categories: &["widgets"],
            http_fetch_sources: &[],
            level: None,
        };
        let bundle = export(payload, spec, &author)
            .map_err(|err| TestCaseError::fail(format!("export failed: {err}")))?;
        let bytes = bundle.to_bytes();
        let identity = bundle.identity();
        prop_assert!(check_author_key(&identity.author).is_ok());
        prop_assert!(check_author_key("not-hex").is_err());

        let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
        let rec = gallery
            .publish(&bytes)
            .map_err(|err| TestCaseError::fail(format!("gallery publish failed: {err}")))?;
        prop_assert!(gallery.lists(&rec.content_hash));
        prop_assert_eq!(gallery.fetch(&rec.content_hash), Some(bytes));

        let hits = gallery
            .search(&SearchQuery {
                text: prog_name.clone(),
                category: Some("widgets".to_owned()),
                limit: Some(10),
            })
            .map_err(|err| TestCaseError::fail(format!("gallery search failed: {err}")))?;
        prop_assert_eq!(hits.len(), 1);
        prop_assert_eq!(hits[0].content_hash, rec.content_hash.clone());

        let too_long = SearchQuery {
            text: "q".repeat(MAX_QUERY_BYTES.saturating_add(1)),
            category: None,
            limit: None,
        };
        prop_assert!(matches!(
            gallery.search(&too_long),
            Err(SearchError::QueryTooLong(_))
        ), "expected Err(SearchError::QueryTooLong)");

        // Standalone SearchIndex insert/remove conservation.
        let mut idx = SearchIndex::rebuild([rec.clone()]);
        prop_assert_eq!(idx.len(), 1);
        idx.remove(&rec.content_hash);
        prop_assert!(idx.is_empty());

        // SignedCollection sign/verify/feature + tamper refusal.
        let signed_coll = SignedCollection::sign(
            &coll_name,
            "Featured Widgets",
            revision,
            vec![identity],
            &operator,
        )
        .map_err(|err| TestCaseError::fail(format!("collection sign failed: {err}")))?;
        let verified_coll = signed_coll
            .verify()
            .map_err(|err| TestCaseError::fail(format!("collection verify failed: {err}")))?;
        prop_assert_eq!(verified_coll.name, coll_name.clone());
        prop_assert_eq!(verified_coll.revision, revision);

        let inserted = gallery
            .feature(&signed_coll)
            .map_err(|err| TestCaseError::fail(format!("gallery feature failed: {err}")))?;
        prop_assert!(inserted);
        prop_assert!(gallery.collection(&verified_coll.operator, &coll_name).is_some());

        let mut tampered = signed_coll;
        let flipped = if tampered.signature.starts_with('0') { '1' } else { '0' };
        tampered.signature.replace_range(0..1, &flipped.to_string());
        prop_assert!(matches!(tampered.verify(), Err(OperatorError::Signature)), "expected Err(OperatorError::Signature)");

        prop_assert!(OperatorOverlay::default().check().is_ok());
    }
}
