//! Cross-module property tests for `program_gallery`,
//! `program_gallery_admission`, and `program_gallery_operator`
//! (`id-worlds` audit batch `20261224-063539`).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramBundle, ProgramSpec, export};
use id_worlds::program_gallery::{Gallery, MAX_QUERY_BYTES, SearchError, SearchQuery};
use id_worlds::program_gallery_admission::{
    Admission, AdmissionConfig, AdmissionPosture, ProgramTombstone, ReasonClass,
    SignedProgramTombstone, TombstoneRole,
};
use id_worlds::program_gallery_operator::{
    MAX_OPERATOR_TAGS, OperatorOverlay, SignedCollection, check_author_key,
};
use id_worlds::program_registry::{AdmitAll, ListQuery, Registry};
use proptest::prelude::*;

fn prog_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{2,16}"
}

fn tag_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,12}"
}

fn reason_class_strategy() -> impl Strategy<Value = ReasonClass> {
    prop_oneof![
        Just(ReasonClass::IllegalContent),
        Just(ReasonClass::Malware),
        Just(ReasonClass::Spam),
        Just(ReasonClass::Policy),
    ]
}

fn export_bundle(
    key: &SigningKey,
    name: &str,
    version: u64,
    desc: &str,
    cat: &str,
    payload: Vec<u8>,
) -> Result<ProgramBundle, TestCaseError> {
    let cats = [cat];
    let spec = ProgramSpec {
        name,
        version,
        licence: Some("MIT"),
        description: Some(desc),
        categories: &cats,
        http_fetch_sources: &[],
        level: None,
    };
    export(payload, spec, key)
        .map_err(|err| TestCaseError::fail(format!("export failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_reviewed_posture_gates_listing_and_search_until_approved(
        author_seed in any::<[u8; 32]>(),
        name in prog_name_strategy(),
        cat in tag_strategy(),
        version in 1u64..500,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let author = SigningKey::from_bytes(&author_seed);
        let bundle = export_bundle(&author, &name, version, "gallery search desc", &cat, payload)?;
        let hash = bundle.identity().content_hash;

        let config = AdmissionConfig {
            posture: AdmissionPosture::Reviewed,
            response_hours: BTreeMap::new(),
            trusted_tombstone_keys: BTreeSet::new(),
        };
        config
            .validate()
            .map_err(|err| TestCaseError::fail(format!("config validate failed: {err}")))?;

        let mut gallery = Gallery::with_admission(
            Registry::in_memory(AdmitAll),
            Admission::with_config(config),
        );
        let _record = gallery
            .publish(&bundle.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;

        // Under Reviewed posture, newly published bundle is pending and hidden from list/search.
        prop_assert!(!gallery.lists(&hash));
        prop_assert_eq!(gallery.pending().len(), 1);
        let before_search = gallery
            .search(&SearchQuery {
                text: name.clone(),
                category: Some(cat.clone()),
                limit: Some(10),
            })
            .map_err(|err| TestCaseError::fail(format!("search before failed: {err}")))?;
        prop_assert!(before_search.is_empty());

        let _approved = gallery
            .approve(&hash)
            .map_err(|err| TestCaseError::fail(format!("approve failed: {err}")))?;
        prop_assert!(gallery.lists(&hash));
        prop_assert!(gallery.pending().is_empty());

        let after_search = gallery
            .search(&SearchQuery {
                text: name,
                category: Some(cat),
                limit: Some(10),
            })
            .map_err(|err| TestCaseError::fail(format!("search after failed: {err}")))?;
        prop_assert_eq!(after_search.len(), 1);
        let found_manifest = after_search[0]
            .verify()
            .map_err(|err| TestCaseError::fail(format!("verify found failed: {err}")))?;
        prop_assert_eq!(found_manifest.content_hash.as_str(), hash.as_str());
    }

    #[test]
    fn prop_author_tombstone_delists_and_blocks_install(
        author_seed in any::<[u8; 32]>(),
        name in prog_name_strategy(),
        cat in tag_strategy(),
        version in 1u64..500,
        reason in reason_class_strategy(),
        issued_at in 1_700_000_000u64..1_800_000_000u64,
    ) {
        let author = SigningKey::from_bytes(&author_seed);
        let bundle = export_bundle(&author, &name, version, "tombstone test", &cat, b"wasm".to_vec())?;
        let identity = bundle.identity();
        let hash = identity.content_hash.clone();

        let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
        let _rec = gallery
            .publish(&bundle.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;
        prop_assert!(gallery.lists(&hash));

        let tombstone = ProgramTombstone {
            record: identity.clone(),
            role: TombstoneRole::Author,
            issuer: identity.author.clone(),
            seq: 1,
            issued_at,
            reason,
            note: Some("withdrawn by author".to_owned()),
        };
        let signed = SignedProgramTombstone::sign(&tombstone, &author)
            .map_err(|err| TestCaseError::fail(format!("sign tombstone failed: {err}")))?;
        let updated = gallery
            .apply_tombstone(signed)
            .map_err(|err| TestCaseError::fail(format!("apply_tombstone failed: {err}")))?;
        prop_assert!(updated);
        prop_assert!(gallery.is_identity_tombstoned(&identity));
        prop_assert!(!gallery.lists(&hash));
        prop_assert!(gallery.tombstones().check_install_allowed(&bundle).is_err());
    }

    #[test]
    fn prop_operator_collection_overlay_and_author_page_roundtrip(
        author_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        prog_name in prog_name_strategy(),
        coll_name in tag_strategy(),
        overlay_tag in tag_strategy(),
        version in 1u64..500,
    ) {
        let author = SigningKey::from_bytes(&author_seed);
        let operator = SigningKey::from_bytes(&op_seed);
        let bundle = export_bundle(&author, &prog_name, version, "curated", "utility", b"data".to_vec())?;
        let identity = bundle.identity();

        let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
        let _rec = gallery
            .publish(&bundle.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;

        let signed_coll = SignedCollection::sign(
            &coll_name,
            "Featured Collection",
            1,
            vec![identity.clone()],
            &operator,
        )
        .map_err(|err| TestCaseError::fail(format!("sign collection failed: {err}")))?;
        let verified = signed_coll
            .verify()
            .map_err(|err| TestCaseError::fail(format!("verify collection failed: {err}")))?;
        let inserted = gallery
            .feature(&signed_coll)
            .map_err(|err| TestCaseError::fail(format!("feature failed: {err}")))?;
        prop_assert!(inserted);
        prop_assert!(gallery.collection(&verified.operator, &coll_name).is_some());

        let mut overlay = OperatorOverlay::default();
        overlay
            .programs
            .insert(identity.content_hash.clone(), vec![overlay_tag.clone()]);
        gallery
            .set_overlay(overlay)
            .map_err(|err| TestCaseError::fail(format!("set_overlay failed: {err}")))?;

        check_author_key(&identity.author)
            .map_err(|err| TestCaseError::fail(format!("check_author_key failed: {err}")))?;
        let page = gallery
            .author_page(&identity.author)
            .map_err(|err| TestCaseError::fail(format!("author_page failed: {err}")))?;
        prop_assert_eq!(page.records.len(), 1);
        prop_assert!(page.operator_tags.contains(&overlay_tag));
    }

    #[test]
    fn prop_remove_and_reinstate_toggle_listing_and_transparency_entry(
        author_seed in any::<[u8; 32]>(),
        name in prog_name_strategy(),
        reason in reason_class_strategy(),
        version in 1u64..500,
        at_secs in 1_700_000_000u64..1_800_000_000u64,
    ) {
        let author = SigningKey::from_bytes(&author_seed);
        let bundle = export_bundle(&author, &name, version, "mod test", "utility", b"mod".to_vec())?;
        let hash = bundle.identity().content_hash;

        let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
        let _rec = gallery
            .publish(&bundle.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;
        prop_assert!(gallery.lists(&hash));
        prop_assert!(gallery.unlisted_by(&hash).is_none());

        let removed = gallery
            .remove(&hash, reason, at_secs, Some("policy hold".to_owned()))
            .map_err(|err| TestCaseError::fail(format!("remove failed: {err}")))?;
        prop_assert!(removed.hides());
        prop_assert!(!gallery.lists(&hash));
        prop_assert!(gallery.unlisted_by(&hash).is_some());
        prop_assert!(gallery.list(&ListQuery::default()).is_empty());

        let reinstated = gallery
            .reinstate(&hash, at_secs + 10, Some("cleared".to_owned()))
            .map_err(|err| TestCaseError::fail(format!("reinstate failed: {err}")))?;
        prop_assert!(!reinstated.hides());
        prop_assert!(gallery.lists(&hash));
        prop_assert!(gallery.unlisted_by(&hash).is_none());
    }

    #[test]
    fn prop_search_query_length_and_overlay_tag_bounds_enforced(
        author_seed in any::<[u8; 32]>(),
        extra in 1usize..64,
    ) {
        let author = SigningKey::from_bytes(&author_seed);
        let bundle = export_bundle(&author, "bounds-app", 1, "desc", "utility", b"ok".to_vec())?;
        let hash = bundle.identity().content_hash;

        let mut gallery = Gallery::new(Registry::in_memory(AdmitAll));
        let _rec = gallery
            .publish(&bundle.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;

        let long_text = "q".repeat(MAX_QUERY_BYTES + extra);
        let search_res = gallery.search(&SearchQuery {
            text: long_text,
            category: None,
            limit: None,
        });
        prop_assert_eq!(search_res, Err(SearchError::QueryTooLong(MAX_QUERY_BYTES + extra)));

        let mut bad_overlay = OperatorOverlay::default();
        let too_many_tags: Vec<String> = (0..=MAX_OPERATOR_TAGS)
            .map(|i| format!("tag-{i}"))
            .collect();
        bad_overlay.programs.insert(hash, too_many_tags);
        prop_assert!(gallery.set_overlay(bad_overlay).is_err());
    }
}
