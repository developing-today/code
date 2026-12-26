//! Cross-module property-based tests for `program_registry`,
//! `program_registry_pkarr`, and `program_publish_state`.
//!
//! Refs #20785.

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramBundle, ProgramIdentity, ProgramSpec, export};
use id_worlds::program_publish_state::{
    ProgramPublishFact, ProgramPublishState, RECORD_KEY_PREFIX, fact_in, parse_fact, record_fact,
    record_key, state_in,
};
use id_worlds::program_registry::{
    AdmitAll, AdmitAuthors, ListQuery, Registry, RegistryError, provenance_conflicts,
    sign_unpublish,
};
use id_worlds::program_registry_pkarr::{
    GalleryPkarrPointer, PKARR_MAX_PACKET_BYTES, check_fetched, resolve_pointers, sign_pointers,
};
use id_worlds::world::Records;
use proptest::prelude::*;

fn make_bundle(
    name: &str,
    version: u64,
    payload: Vec<u8>,
    author: &SigningKey,
) -> Result<ProgramBundle, TestCaseError> {
    export(
        payload,
        ProgramSpec {
            name,
            version,
            licence: Some("MIT"),
            description: Some("audit test bundle"),
            categories: &["audit-test"],
            http_fetch_sources: &[],
            level: None,
        },
        author,
    )
    .map_err(|err| TestCaseError::fail(format!("export failed: {err}")))
}

fn valid_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,24}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_registry_publish_pkarr_pointer_and_publish_state_roundtrip(
        seed in any::<[u8; 32]>(),
        name in valid_name_strategy(),
        version in 1_u64..10_000,
        payload in prop::collection::vec(any::<u8>(), 1..128),
        timestamp_us in 1_u64..1_000_000_000,
    ) {
        let author = SigningKey::from_bytes(&seed);
        let bundle = make_bundle(&name, version, payload, &author)?;
        let raw = bundle.to_bytes();

        let mut registry = Registry::in_memory(AdmitAll);
        let record = registry
            .publish(&raw)
            .map_err(|err| TestCaseError::fail(format!("registry publish failed: {err}")))?;
        prop_assert_eq!(registry.len(), 1);
        prop_assert!(record.describes(&bundle));

        let pointer = GalleryPkarrPointer::from_manifest(bundle.manifest());
        prop_assert_eq!(pointer.identity(), bundle.identity());
        let encoded = pointer
            .encode()
            .map_err(|err| TestCaseError::fail(format!("pointer encode failed: {err}")))?;
        prop_assert!(encoded.len() <= PKARR_MAX_PACKET_BYTES);
        let decoded = GalleryPkarrPointer::decode(&encoded)
            .map_err(|err| TestCaseError::fail(format!("pointer decode failed: {err}")))?;
        prop_assert_eq!(&decoded, &pointer);

        let item = sign_pointers(&author, std::slice::from_ref(&pointer), timestamp_us)
            .map_err(|err| TestCaseError::fail(format!("sign_pointers failed: {err}")))?;
        let pub_bytes = author.verifying_key().to_bytes();
        let (resolved_ts, resolved_ptrs) = resolve_pointers(&pub_bytes, &item.to_relay_payload())
            .map_err(|err| TestCaseError::fail(format!("resolve_pointers failed: {err}")))?;
        prop_assert_eq!(resolved_ts, timestamp_us);
        prop_assert_eq!(resolved_ptrs, vec![pointer.clone()]);

        let fetched = registry
            .fetch(&pointer.content_hash)
            .ok_or_else(|| TestCaseError::fail("bundle missing from registry"))?;
        let fetched_bundle = ProgramBundle::decode(&fetched)
            .map_err(|err| TestCaseError::fail(format!("fetched decode failed: {err}")))?;
        check_fetched(&pointer, &fetched_bundle)
            .map_err(|err| TestCaseError::fail(format!("check_fetched failed: {err}")))?;
        prop_assert_eq!(fetched_bundle.identity(), bundle.identity());

        let fact = ProgramPublishFact::published(bundle.identity(), record)
            .map_err(|err| TestCaseError::fail(format!("published fact failed: {err}")))?;
        let mut records = Records::new();
        record_fact(&mut records, &fact)
            .map_err(|err| TestCaseError::fail(format!("record_fact failed: {err}")))?;

        let read_state = state_in(&records, &bundle.identity())
            .map_err(|err| TestCaseError::fail(format!("state_in failed: {err}")))?;
        prop_assert_eq!(read_state, ProgramPublishState::Published);
        let read_fact = fact_in(&records, &bundle.identity())
            .map_err(|err| TestCaseError::fail(format!("fact_in failed: {err}")))?;
        prop_assert_eq!(read_fact, Some(fact.clone()));

        let fact_json = serde_json::to_value(&fact)
            .map_err(|err| TestCaseError::fail(format!("serialize fact failed: {err}")))?;
        let reparsed = parse_fact(&fact_json)
            .map_err(|err| TestCaseError::fail(format!("parse_fact failed: {err}")))?;
        prop_assert_eq!(reparsed, fact);
    }

    #[test]
    fn prop_unpublish_signature_author_binding_and_republish_block(
        author_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        name in valid_name_strategy(),
        version in 1_u64..1_000,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(author_seed != other_seed);
        let author = SigningKey::from_bytes(&author_seed);
        let other = SigningKey::from_bytes(&other_seed);
        let bundle = make_bundle(&name, version, payload, &author)?;
        let raw = bundle.to_bytes();
        let hash = bundle.identity().content_hash;

        let mut restricted = Registry::in_memory(AdmitAuthors::new([other.verifying_key()]));
        prop_assert!(restricted.publish(&raw).is_err());

        let mut registry = Registry::in_memory(AdmitAuthors::new([author.verifying_key()]));
        let _ = registry
            .publish(&raw)
            .map_err(|err| TestCaseError::fail(format!("authorized publish failed: {err}")))?;

        let forged_sig = sign_unpublish(&hash, &other);
        let forged_err = registry.unpublish(&hash, &forged_sig);
        prop_assert!(matches!(forged_err, Err(RegistryError::UnpublishSignature)));
        prop_assert_eq!(registry.len(), 1);

        let valid_sig = sign_unpublish(&hash, &author);
        let withdrawn = registry
            .unpublish(&hash, &valid_sig)
            .map_err(|err| TestCaseError::fail(format!("valid unpublish failed: {err}")))?;
        prop_assert!(withdrawn.describes(&bundle));
        prop_assert!(registry.is_empty());
        prop_assert!(registry.list(&ListQuery::default()).is_empty());

        // Withdrawn content hash cannot be re-published.
        prop_assert!(registry.publish(&raw).is_err());
    }

    #[test]
    fn prop_provenance_conflicts_detects_same_version_distinct_payloads(
        seed in any::<[u8; 32]>(),
        name in valid_name_strategy(),
        version in 1_u64..5_000,
        payload_a in prop::collection::vec(any::<u8>(), 1..48),
        payload_b in prop::collection::vec(any::<u8>(), 1..48),
    ) {
        prop_assume!(payload_a != payload_b);
        let author = SigningKey::from_bytes(&seed);
        let bundle_a = make_bundle(&name, version, payload_a, &author)?;
        let bundle_b = make_bundle(&name, version, payload_b, &author)?;
        let bundle_next = make_bundle(&name, version.saturating_add(1), b"next".to_vec(), &author)?;

        let rec_a = bundle_a.record();
        let rec_b = bundle_b.record();
        let rec_next = bundle_next.record();

        let conflicts = provenance_conflicts(&[rec_a.clone(), rec_b]);
        prop_assert_eq!(conflicts.len(), 1);
        prop_assert_eq!(&conflicts[0].first, &bundle_a.identity());
        prop_assert_eq!(&conflicts[0].second, &bundle_b.identity());

        let clean = provenance_conflicts(&[rec_a.clone(), rec_a, rec_next]);
        prop_assert!(clean.is_empty());
    }

    #[test]
    fn prop_publish_state_draft_isolation_and_record_key_uniqueness(
        seed in any::<[u8; 32]>(),
        name in valid_name_strategy(),
        v1 in 1_u64..5_000,
        payload in prop::collection::vec(any::<u8>(), 1..48),
    ) {
        let author = SigningKey::from_bytes(&seed);
        let b1 = make_bundle(&name, v1, payload, &author)?;
        let id1 = b1.identity();
        let id2 = ProgramIdentity {
            version: v1.saturating_add(1),
            ..id1.clone()
        };

        let k1 = record_key(&id1);
        let k2 = record_key(&id2);
        prop_assert!(k1.starts_with(RECORD_KEY_PREFIX));
        prop_assert!(k2.starts_with(RECORD_KEY_PREFIX));
        prop_assert_ne!(k1, k2);

        let mut records = Records::new();
        let draft1 = ProgramPublishFact::draft(id1.clone());
        record_fact(&mut records, &draft1)
            .map_err(|err| TestCaseError::fail(format!("record draft failed: {err}")))?;

        let st1 = state_in(&records, &id1)
            .map_err(|err| TestCaseError::fail(format!("state_in v1 failed: {err}")))?;
        let st2 = state_in(&records, &id2)
            .map_err(|err| TestCaseError::fail(format!("state_in v2 failed: {err}")))?;
        let f2 = fact_in(&records, &id2)
            .map_err(|err| TestCaseError::fail(format!("fact_in v2 failed: {err}")))?;
        prop_assert_eq!(st1, ProgramPublishState::Draft);
        prop_assert_eq!(st2, ProgramPublishState::Draft);
        prop_assert_eq!(f2, None);

        // Cross-version publication record must be refused.
        prop_assert!(ProgramPublishFact::published(id2, b1.record()).is_err());
    }

    #[test]
    fn prop_pkarr_pointer_rejects_separator_chars_and_tampered_payload(
        seed in any::<[u8; 32]>(),
        prefix in "[a-z]{1,8}",
        suffix in "[a-z]{1,8}",
        use_eq in any::<bool>(),
        flip_idx in 0_usize..64,
        timestamp_us in 1_u64..1_000_000,
    ) {
        let author = SigningKey::from_bytes(&seed);
        let good_bundle = make_bundle(&prefix, 1, b"pkarr-payload".to_vec(), &author)?;
        let good_ptr = GalleryPkarrPointer::from_manifest(good_bundle.manifest());

        let sep = if use_eq { '=' } else { ';' };
        let bad_ptr = GalleryPkarrPointer {
            name: format!("{prefix}{sep}{suffix}"),
            ..good_ptr.clone()
        };
        prop_assert!(bad_ptr.encode().is_err());

        let item = sign_pointers(&author, std::slice::from_ref(&good_ptr), timestamp_us)
            .map_err(|err| TestCaseError::fail(format!("sign_pointers failed: {err}")))?;
        let mut tampered = item.to_relay_payload();
        if !tampered.is_empty() {
            let idx = flip_idx % tampered.len();
            tampered[idx] ^= 0x01;
            let pub_bytes = author.verifying_key().to_bytes();
            prop_assert!(resolve_pointers(&pub_bytes, &tampered).is_err());
        }
    }
}
