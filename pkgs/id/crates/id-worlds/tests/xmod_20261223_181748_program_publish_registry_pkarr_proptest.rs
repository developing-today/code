#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based tests for `program_publish_state`,
//! `program_registry`, and `program_registry_pkarr` (Refs #20785).
//!
//! Producer: Gemini | Timestamp: 2026-12-23T18:17:48-06:00 (2026-12-24T00:17:48Z)

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramBundle, ProgramSpec, export};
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

fn make_bundle(author: &SigningKey, name: &str, version: u64, payload: &[u8]) -> ProgramBundle {
    export(
        payload.to_vec(),
        ProgramSpec {
            name,
            version,
            licence: None,
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        },
        author,
    )
    .unwrap()
}

fn safe_program_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,20}".prop_map(String::from)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn published_bundle_roundtrips_registry_records_and_pkarr_pointer(
        seed in 1_u8..=250,
        name in safe_program_name(),
        version in 1_u64..=500,
        payload in prop::collection::vec(any::<u8>(), 1..=96),
        timestamp_us in 1_000_000_u64..=2_000_000_000_000_000,
    ) {
        let author = SigningKey::from_bytes(&[seed; 32]);
        let bundle = make_bundle(&author, &name, version, &payload);
        let id = bundle.identity();
        let bytes = bundle.to_bytes();

        // Publish into registry and verify idempotent re-publish.
        let mut registry = Registry::in_memory(AdmitAll);
        let rec1 = registry.publish(&bytes).unwrap();
        let rec2 = registry.publish(&bytes).unwrap();
        prop_assert_eq!(&rec1, &rec2);
        prop_assert_eq!(registry.len(), 1);

        // Record publish-state fact in world records.
        let mut records = Records::default();
        prop_assert_eq!(state_in(&records, &id).unwrap(), ProgramPublishState::Draft);
        let fact = ProgramPublishFact::published(id.clone(), rec1.clone()).unwrap();
        record_fact(&mut records, &fact).unwrap();
        prop_assert!(record_key(&id).starts_with(RECORD_KEY_PREFIX));
        prop_assert_eq!(state_in(&records, &id).unwrap(), ProgramPublishState::Published);
        let stored = fact_in(&records, &id).unwrap().unwrap();
        prop_assert_eq!(&stored, &fact);
        let encoded_val = serde_json::to_value(&fact).unwrap();
        prop_assert_eq!(parse_fact(&encoded_val).unwrap(), fact);

        // Encode, sign, and resolve pkarr pointer, then fetch and verify from registry.
        let pointer = GalleryPkarrPointer::from_manifest(bundle.manifest());
        let txt = pointer.encode().unwrap();
        prop_assert!(txt.len() <= PKARR_MAX_PACKET_BYTES);
        prop_assert_eq!(&GalleryPkarrPointer::decode(&txt).unwrap(), &pointer);

        let item = sign_pointers(&author, std::slice::from_ref(&pointer), timestamp_us).unwrap();
        let (resolved_ts, resolved_ptrs) =
            resolve_pointers(author.verifying_key().as_bytes(), &item.to_relay_payload()).unwrap();
        prop_assert_eq!(resolved_ts, timestamp_us);
        prop_assert_eq!(resolved_ptrs.len(), 1);
        prop_assert_eq!(&resolved_ptrs[0], &pointer);

        let fetched_bytes = registry.fetch(&resolved_ptrs[0].content_hash).unwrap();
        let fetched_bundle = ProgramBundle::decode(&fetched_bytes).unwrap();
        prop_assert!(check_fetched(&resolved_ptrs[0], &fetched_bundle).is_ok());
    }

    #[test]
    fn pkarr_pointer_rejects_separator_names_while_registry_and_records_accept_them(
        seed in 1_u8..=250,
        prefix in "[a-z]{1,8}",
        suffix in "[a-z]{1,8}",
        sep in prop_oneof![Just(';'), Just('=')],
        version in 1_u64..=100,
        payload in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let author = SigningKey::from_bytes(&[seed; 32]);
        let sep_name = format!("{prefix}{sep}{suffix}");
        let bundle = make_bundle(&author, &sep_name, version, &payload);
        let id = bundle.identity();

        // Registry and world records accept separator characters cleanly.
        let mut registry = Registry::in_memory(AdmitAll);
        let rec = registry.publish(&bundle.to_bytes()).unwrap();
        let mut records = Records::default();
        let fact = ProgramPublishFact::published(id.clone(), rec).unwrap();
        record_fact(&mut records, &fact).unwrap();
        prop_assert_eq!(state_in(&records, &id).unwrap(), ProgramPublishState::Published);

        // Pkarr TXT encoding must refuse ';' and '=' in program names.
        let ptr = GalleryPkarrPointer::from_manifest(bundle.manifest());
        prop_assert!(ptr.encode().is_err());

        // For a clean name, mutating version or appending unknown fields fails decode.
        let clean = make_bundle(&author, &format!("{prefix}-{suffix}"), version, &payload);
        let valid_txt = GalleryPkarrPointer::from_manifest(clean.manifest()).encode().unwrap();
        prop_assert!(GalleryPkarrPointer::decode(&format!("{valid_txt};extra=1")).is_err(), "assertion failed");
        prop_assert!(GalleryPkarrPointer::decode(&valid_txt.replacen("v=1", "v=2", 1)).is_err());
    }

    #[test]
    fn registry_unpublish_blocks_republish_and_provenance_conflicts_detects_equivocation(
        seed_a in 1_u8..=120,
        seed_b in 121_u8..=240,
        name in safe_program_name(),
        version in 1_u64..=200,
        mut payload_a in prop::collection::vec(any::<u8>(), 4..=48),
    ) {
        let author = SigningKey::from_bytes(&[seed_a; 32]);
        let intruder = SigningKey::from_bytes(&[seed_b; 32]);
        let mut payload_b = payload_a.clone();
        payload_b[0] = payload_b[0].wrapping_add(1);
        if payload_a == payload_b {
            payload_a.push(0xAA);
        }

        let bundle_a = make_bundle(&author, &name, version, &payload_a);
        let bundle_b = make_bundle(&author, &name, version, &payload_b);
        let id_a = bundle_a.identity();
        let id_b = bundle_b.identity();
        prop_assert_ne!(&id_a.content_hash, &id_b.content_hash);

        let mut registry = Registry::in_memory(AdmitAll);
        let rec_a = registry.publish(&bundle_a.to_bytes()).unwrap();

        // Same (author, name, version) with different content hash is a provenance violation.
        let err = registry.publish(&bundle_b.to_bytes()).unwrap_err();
        prop_assert_eq!(err.code(), "provenance_violation");
        prop_assert!(matches!(err, RegistryError::ProvenanceViolation { .. }), "assertion failed");

        // Provenance conflict scanner flags equivocation once and ignores duplicates.
        prop_assert!(provenance_conflicts(&[rec_a.clone(), rec_a.clone()]).is_empty());
        let conflicts = provenance_conflicts(&[rec_a, bundle_b.record()]);
        prop_assert_eq!(conflicts.len(), 1);
        prop_assert_eq!(&conflicts[0].first, &id_a);
        prop_assert_eq!(&conflicts[0].second, &id_b);

        // Wrong signer cannot unpublish.
        let bad_sig = sign_unpublish(&id_a.content_hash, &intruder);
        prop_assert!(matches!(
            registry.unpublish(&id_a.content_hash, &bad_sig),
            Err(RegistryError::UnpublishSignature)
        ));

        // Author's signed unpublish removes listing and permanently blocks republish.
        let good_sig = sign_unpublish(&id_a.content_hash, &author);
        registry.unpublish(&id_a.content_hash, &good_sig).unwrap();
        prop_assert!(registry.is_empty());
        prop_assert!(matches!(
            registry.publish(&bundle_a.to_bytes()),
            Err(RegistryError::Withdrawn(_))
        ));
    }

    #[test]
    fn admit_authors_policy_gates_registry_without_affecting_local_draft_state(
        seed_allowed in 1_u8..=120,
        seed_blocked in 121_u8..=240,
        name_a in safe_program_name(),
        name_b in safe_program_name(),
        version in 1_u64..=100,
        payload in prop::collection::vec(any::<u8>(), 2..=40),
    ) {
        let allowed = SigningKey::from_bytes(&[seed_allowed; 32]);
        let blocked = SigningKey::from_bytes(&[seed_blocked; 32]);
        let bundle_allowed = make_bundle(&allowed, &name_a, version, &payload);
        let bundle_blocked = make_bundle(&blocked, &name_b, version, &payload);

        let mut registry = Registry::in_memory(AdmitAuthors::new([allowed.verifying_key()]));
        let rec_allowed = registry.publish(&bundle_allowed.to_bytes()).unwrap();
        let err = registry.publish(&bundle_blocked.to_bytes()).unwrap_err();
        prop_assert_eq!(err.code(), "not_admitted");
        prop_assert!(matches!(err, RegistryError::NotAdmitted(_)));

        // Local records still allow Draft for blocked author, and reject mismatched published record.
        let mut records = Records::default();
        let draft_blocked = ProgramPublishFact::draft(bundle_blocked.identity());
        record_fact(&mut records, &draft_blocked).unwrap();
        prop_assert_eq!(
            state_in(&records, &bundle_blocked.identity()).unwrap(),
            ProgramPublishState::Draft
        );
        prop_assert!(
            ProgramPublishFact::published(bundle_blocked.identity(), rec_allowed).is_err()
        );
    }

    #[test]
    fn multi_program_pkarr_packet_resolves_all_pointers_and_matches_registry_list(
        seed in 1_u8..=250,
        count in 1_usize..=3,
        base_version in 1_u64..=50,
        timestamp_us in 1_000_000_u64..=1_900_000_000_000_000,
    ) {
        let author = SigningKey::from_bytes(&[seed; 32]);
        let mut registry = Registry::in_memory(AdmitAll);
        let mut pointers = Vec::with_capacity(count);

        for i in 0..count {
            let name = format!("prog-{i}");
            let payload = format!("wasm-payload-{seed}-{i}");
            let bundle = make_bundle(&author, &name, base_version + i as u64, payload.as_bytes());
            registry.publish(&bundle.to_bytes()).unwrap();
            pointers.push(GalleryPkarrPointer::from_manifest(bundle.manifest()));
        }

        let item = sign_pointers(&author, &pointers, timestamp_us).unwrap();
        let (ts, resolved) =
            resolve_pointers(author.verifying_key().as_bytes(), &item.to_relay_payload()).unwrap();
        prop_assert_eq!(ts, timestamp_us);
        prop_assert_eq!(&resolved, &pointers);

        let listed = registry.list(&ListQuery::default());
        prop_assert_eq!(listed.len(), count);
        for ptr in &resolved {
            let (rec, id) = registry.get(&ptr.content_hash).unwrap();
            prop_assert_eq!(id, ptr.identity());
            prop_assert!(rec.verify().is_ok());
        }
    }
}
