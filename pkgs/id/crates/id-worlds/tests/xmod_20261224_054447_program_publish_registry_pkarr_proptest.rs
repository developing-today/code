//! Cross-module property tests for `program_publish_state`, `program_registry`,
//! and `program_registry_pkarr` (`id-worlds` audit batch `20261224-054447`).

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramBundle, ProgramSpec, export};
use id_worlds::program_publish_state::{
    ProgramPublishFact, ProgramPublishState, RECORD_KEY_PREFIX, fact_in, record_fact, record_key,
    state_in,
};
use id_worlds::program_registry::{AdmitAll, AdmitAuthors, ListQuery, Registry, sign_unpublish};
use id_worlds::program_registry_pkarr::{
    GALLERY_RECORD_LABEL, GalleryPkarrPointer, PKARR_MAX_PACKET_BYTES, check_fetched,
    resolve_pointers, sign_pointers,
};
use id_worlds::world::Records;
use proptest::prelude::*;

fn prog_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,18}"
}

fn export_bundle(
    seed: [u8; 32],
    name: &str,
    version: u64,
    payload: Vec<u8>,
) -> Result<(SigningKey, ProgramBundle), TestCaseError> {
    let key = SigningKey::from_bytes(&seed);
    let spec = ProgramSpec {
        name,
        version,
        licence: Some("MIT"),
        description: Some("xmod proptest bundle"),
        categories: &["utility"],
        http_fetch_sources: &[],
        level: None,
    };
    let bundle = export(payload, spec, &key)
        .map_err(|err| TestCaseError::fail(format!("export failed: {err}")))?;
    Ok((key, bundle))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_publish_state_registry_and_pkarr_pointer_roundtrip(
        seed in any::<[u8; 32]>(),
        name in prog_name_strategy(),
        version in 1u64..1000,
        payload in prop::collection::vec(any::<u8>(), 1..128),
        timestamp_us in 1u64..1_000_000_000_000u64,
    ) {
        let (key, bundle) = export_bundle(seed, &name, version, payload)?;
        let identity = bundle.identity();

        let mut registry = Registry::in_memory(AdmitAll);
        let record = registry
            .publish(&bundle.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("registry publish failed: {err}")))?;

        let mut records = Records::new();
        let initial_state = state_in(&records, &identity)
            .map_err(|err| TestCaseError::fail(format!("initial state_in failed: {err}")))?;
        prop_assert_eq!(initial_state, ProgramPublishState::Draft);

        let fact = ProgramPublishFact::published(identity.clone(), record.clone())
            .map_err(|err| TestCaseError::fail(format!("published fact failed: {err}")))?;
        record_fact(&mut records, &fact)
            .map_err(|err| TestCaseError::fail(format!("record_fact failed: {err}")))?;

        let stored_state = state_in(&records, &identity)
            .map_err(|err| TestCaseError::fail(format!("stored state_in failed: {err}")))?;
        prop_assert_eq!(stored_state, ProgramPublishState::Published);
        let stored_fact = fact_in(&records, &identity)
            .map_err(|err| TestCaseError::fail(format!("fact_in failed: {err}")))?;
        prop_assert_eq!(stored_fact, Some(fact));

        let pointer = GalleryPkarrPointer::from_manifest(bundle.manifest());
        let encoded = pointer
            .encode()
            .map_err(|err| TestCaseError::fail(format!("pointer encode failed: {err}")))?;
        let decoded = GalleryPkarrPointer::decode(&encoded)
            .map_err(|err| TestCaseError::fail(format!("pointer decode failed: {err}")))?;
        prop_assert_eq!(&decoded, &pointer);

        let item = sign_pointers(&key, std::slice::from_ref(&pointer), timestamp_us)
            .map_err(|err| TestCaseError::fail(format!("sign_pointers failed: {err}")))?;
        let pub_bytes = key.verifying_key().to_bytes();
        let (resolved_ts, resolved) = resolve_pointers(&pub_bytes, &item.to_relay_payload())
            .map_err(|err| TestCaseError::fail(format!("resolve_pointers failed: {err}")))?;
        prop_assert_eq!(resolved_ts, timestamp_us);
        prop_assert_eq!(resolved.as_slice(), std::slice::from_ref(&pointer));

        let fetched_bytes = registry
            .fetch(&pointer.content_hash)
            .ok_or_else(|| TestCaseError::fail("registry fetch returned None"))?;
        let fetched_bundle = ProgramBundle::decode(&fetched_bytes)
            .map_err(|err| TestCaseError::fail(format!("decode fetched bundle failed: {err}")))?;
        check_fetched(&pointer, &fetched_bundle)
            .map_err(|err| TestCaseError::fail(format!("check_fetched failed: {err}")))?;
        prop_assert_eq!(GALLERY_RECORD_LABEL, "_idg");
    }

    #[test]
    fn prop_registry_admit_authors_gates_publish_and_pkarr_signing(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        name in prog_name_strategy(),
        version in 1u64..500,
        payload in prop::collection::vec(any::<u8>(), 1..64),
        timestamp_us in 1u64..1_000_000_000u64,
    ) {
        prop_assume!(seed_a != seed_b);
        let (key_a, bundle_a) = export_bundle(seed_a, &name, version, payload.clone())?;
        let (key_b, bundle_b) = export_bundle(seed_b, &name, version, payload)?;

        let mut registry = Registry::in_memory(AdmitAuthors::new([key_a.verifying_key()]));
        let admitted = registry.publish(&bundle_a.to_bytes());
        prop_assert!(admitted.is_ok());
        let rejected = registry.publish(&bundle_b.to_bytes());
        prop_assert!(rejected.is_err());
        prop_assert_eq!(registry.len(), 1);

        let pointer_a = GalleryPkarrPointer::from_manifest(bundle_a.manifest());
        let wrong_signer = sign_pointers(&key_b, std::slice::from_ref(&pointer_a), timestamp_us);
        prop_assert!(wrong_signer.is_err());
    }

    #[test]
    fn prop_unpublish_removes_from_registry_while_draft_fact_stays_valid(
        seed in any::<[u8; 32]>(),
        name in prog_name_strategy(),
        version in 1u64..500,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let (key, bundle) = export_bundle(seed, &name, version, payload)?;
        let identity = bundle.identity();
        let hash = identity.content_hash.clone();

        let mut registry = Registry::in_memory(AdmitAll);
        let record = registry
            .publish(&bundle.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;

        let mut records = Records::new();
        let pub_fact = ProgramPublishFact::published(identity.clone(), record)
            .map_err(|err| TestCaseError::fail(format!("published fact failed: {err}")))?;
        record_fact(&mut records, &pub_fact)
            .map_err(|err| TestCaseError::fail(format!("record published failed: {err}")))?;

        let sig = sign_unpublish(&hash, &key);
        let removed = registry
            .unpublish(&hash, &sig)
            .map_err(|err| TestCaseError::fail(format!("unpublish failed: {err}")))?;
        let removed_manifest = removed
            .verify()
            .map_err(|err| TestCaseError::fail(format!("verify removed failed: {err}")))?;
        prop_assert_eq!(removed_manifest.content_hash, hash);
        prop_assert!(registry.get(&identity.content_hash).is_none());
        prop_assert!(registry.fetch(&identity.content_hash).is_none());
        prop_assert!(registry.is_empty());

        let draft_fact = ProgramPublishFact::draft(identity.clone());
        draft_fact
            .validate()
            .map_err(|err| TestCaseError::fail(format!("draft validate failed: {err}")))?;
        record_fact(&mut records, &draft_fact)
            .map_err(|err| TestCaseError::fail(format!("record draft failed: {err}")))?;
        let state = state_in(&records, &identity)
            .map_err(|err| TestCaseError::fail(format!("state_in failed: {err}")))?;
        prop_assert_eq!(state, ProgramPublishState::Draft);
        prop_assert!(record_key(&identity).starts_with(RECORD_KEY_PREFIX));
    }

    #[test]
    fn prop_pkarr_pointer_rejects_mismatched_bundle_and_wrong_author_key(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        name in prog_name_strategy(),
        v1 in 1u64..500,
        delta in 1u64..100,
        payload in prop::collection::vec(any::<u8>(), 1..64),
        timestamp_us in 1u64..1_000_000_000u64,
    ) {
        prop_assume!(seed_a != seed_b);
        let (key_a, bundle_v1) = export_bundle(seed_a, &name, v1, payload.clone())?;
        let (_key_a2, bundle_v2) = export_bundle(seed_a, &name, v1 + delta, payload)?;
        let key_b = SigningKey::from_bytes(&seed_b);

        let pointer_v1 = GalleryPkarrPointer::from_manifest(bundle_v1.manifest());
        prop_assert!(check_fetched(&pointer_v1, &bundle_v1).is_ok());
        prop_assert!(check_fetched(&pointer_v1, &bundle_v2).is_err());

        let item = sign_pointers(&key_a, std::slice::from_ref(&pointer_v1), timestamp_us)
            .map_err(|err| TestCaseError::fail(format!("sign_pointers failed: {err}")))?;
        let wrong_pub = key_b.verifying_key().to_bytes();
        prop_assert!(resolve_pointers(&wrong_pub, &item.to_relay_payload()).is_err());
    }

    #[test]
    fn prop_pkarr_packet_respects_max_packet_budget_and_list_query_filter(
        seed in any::<[u8; 32]>(),
        name_a in prog_name_strategy(),
        name_b in prog_name_strategy(),
        v_a in 1u64..200,
        v_b in 1u64..200,
        payload_a in prop::collection::vec(any::<u8>(), 1..48),
        payload_b in prop::collection::vec(any::<u8>(), 1..48),
        timestamp_us in 1u64..1_000_000_000u64,
    ) {
        prop_assume!(name_a != name_b);
        let (key, bundle_a) = export_bundle(seed, &name_a, v_a, payload_a)?;
        let (_key2, bundle_b) = export_bundle(seed, &name_b, v_b, payload_b)?;

        let mut registry = Registry::in_memory(AdmitAll);
        let _rec_a = registry
            .publish(&bundle_a.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("publish a failed: {err}")))?;
        let _rec_b = registry
            .publish(&bundle_b.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("publish b failed: {err}")))?;

        let ptr_a = GalleryPkarrPointer::from_manifest(bundle_a.manifest());
        let ptr_b = GalleryPkarrPointer::from_manifest(bundle_b.manifest());
        let item = sign_pointers(&key, &[ptr_a, ptr_b], timestamp_us)
            .map_err(|err| TestCaseError::fail(format!("sign_pointers pair failed: {err}")))?;
        prop_assert!(item.dns_packet.len() <= PKARR_MAX_PACKET_BYTES);

        let query_a = ListQuery {
            author: Some(bundle_a.identity().author),
            name: Some(name_a.clone()),
        };
        let listed_a = registry.list(&query_a);
        prop_assert_eq!(listed_a.len(), 1);
        let listed_manifest = listed_a[0]
            .verify()
            .map_err(|err| TestCaseError::fail(format!("verify listed failed: {err}")))?;
        let identity_a = bundle_a.identity();
        prop_assert_eq!(listed_manifest.content_hash.as_str(), identity_a.content_hash.as_str());
        prop_assert_ne!(record_key(&bundle_a.identity()), record_key(&bundle_b.identity()));
    }
}
