//! Property-based tests for `program_publish_state`, `program_registry`, and
//! `program_registry_pkarr` (`Refs #20785`).

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramSpec, export};
use id_worlds::program_publish_state::{
    ProgramPublishFact, ProgramPublishState, RECORD_KEY_PREFIX, fact_in, record_fact, record_key,
    state_in,
};
use id_worlds::program_registry::{AdmitAuthors, ListQuery, Registry, provenance_conflicts};
use id_worlds::program_registry_pkarr::{
    GALLERY_RECORD_LABEL, GalleryPkarrPointer, PKARR_MAX_PACKET_BYTES, check_fetched,
    resolve_pointers, sign_pointers,
};
use id_worlds::world::Records;
use proptest::prelude::*;

fn make_bundle(
    author: &SigningKey,
    name: &str,
    version: u64,
    tag: &[u8],
) -> Result<id_worlds::program_bundle::ProgramBundle, TestCaseError> {
    let mut payload = b"\0asm\x01\0\0\0".to_vec();
    payload.extend_from_slice(tag);
    export(
        payload,
        ProgramSpec {
            name,
            version,
            licence: Some("MIT"),
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        },
        author,
    )
    .map_err(|e| TestCaseError::fail(format!("export failed: {e}")))
}

proptest! {
    #[test]
    fn publish_state_defaults_to_draft_and_transitions_to_published(
        seed in any::<u8>(),
        name in "[a-z][a-z0-9_-]{1,16}",
        version in 1_u64..1000_u64,
        tag in proptest::collection::vec(any::<u8>(), 1..24),
    ) {
        let author = SigningKey::from_bytes(&[seed; 32]);
        let bundle = make_bundle(&author, &name, version, &tag)?;
        let id = bundle.identity();
        prop_assert!(record_key(&id).starts_with(RECORD_KEY_PREFIX));

        let mut records = Records::new();
        let initial = state_in(&records, &id)
            .map_err(|e| TestCaseError::fail(format!("initial state_in failed: {e}")))?;
        prop_assert_eq!(initial, ProgramPublishState::Draft);
        let initial_fact = fact_in(&records, &id)
            .map_err(|e| TestCaseError::fail(format!("initial fact_in failed: {e}")))?;
        prop_assert!(initial_fact.is_none());

        let draft = ProgramPublishFact::draft(id.clone());
        draft
            .validate()
            .map_err(|e| TestCaseError::fail(format!("draft validate failed: {e}")))?;
        record_fact(&mut records, &draft)
            .map_err(|e| TestCaseError::fail(format!("record draft failed: {e}")))?;
        let draft_state = state_in(&records, &id)
            .map_err(|e| TestCaseError::fail(format!("draft state_in failed: {e}")))?;
        prop_assert_eq!(draft_state, ProgramPublishState::Draft);

        let published = ProgramPublishFact::published(id.clone(), bundle.record())
            .map_err(|e| TestCaseError::fail(format!("published fact failed: {e}")))?;
        published
            .validate()
            .map_err(|e| TestCaseError::fail(format!("published validate failed: {e}")))?;
        record_fact(&mut records, &published)
            .map_err(|e| TestCaseError::fail(format!("record published failed: {e}")))?;

        let pub_state = state_in(&records, &id)
            .map_err(|e| TestCaseError::fail(format!("pub state_in failed: {e}")))?;
        prop_assert_eq!(pub_state, ProgramPublishState::Published);
        let stored = fact_in(&records, &id)
            .map_err(|e| TestCaseError::fail(format!("pub fact_in failed: {e}")))?;
        prop_assert_eq!(stored, Some(published));
    }

    #[test]
    fn registry_rejects_unlisted_author_and_persists_allowed_bundle(
        allowed_seed in 0_u8..128_u8,
        outsider_offset in 1_u8..127_u8,
        name in "[a-z][a-z0-9_-]{1,14}",
        version in 1_u64..100_u64,
    ) {
        let allowed = SigningKey::from_bytes(&[allowed_seed; 32]);
        let outsider = SigningKey::from_bytes(&[allowed_seed.wrapping_add(outsider_offset); 32]);
        let dir = tempfile::tempdir()
            .map_err(|e| TestCaseError::fail(format!("tempdir failed: {e}")))?;

        let mut reg = Registry::open_dir(dir.path(), AdmitAuthors::new([allowed.verifying_key()]))
            .map_err(|e| TestCaseError::fail(format!("open_dir failed: {e}")))?;
        prop_assert!(reg.is_empty());

        let rogue_bytes = make_bundle(&outsider, &name, version, b"rogue")?.to_bytes();
        prop_assert!(reg.publish(&rogue_bytes).is_err());
        prop_assert!(reg.is_empty());

        let legit_bytes = make_bundle(&allowed, &name, version, b"legit")?.to_bytes();
        let rec = reg
            .publish(&legit_bytes)
            .map_err(|e| TestCaseError::fail(format!("publish allowed failed: {e}")))?;
        prop_assert_eq!(reg.len(), 1);
        prop_assert!(provenance_conflicts(&[rec]).is_empty());

        let reopened =
            Registry::open_dir(dir.path(), AdmitAuthors::new([allowed.verifying_key()]))
                .map_err(|e| TestCaseError::fail(format!("reopen failed: {e}")))?;
        prop_assert_eq!(reopened.list(&ListQuery::default()).len(), 1);
    }

    #[test]
    fn pkarr_pointer_encode_decode_roundtrips_and_matches_bundle(
        seed in any::<u8>(),
        name in "[a-z][a-z0-9_-]{1,14}",
        version in 1_u64..500_u64,
        tag in proptest::collection::vec(any::<u8>(), 1..20),
    ) {
        let author = SigningKey::from_bytes(&[seed; 32]);
        let bundle = make_bundle(&author, &name, version, &tag)?;
        let ptr = GalleryPkarrPointer::from_manifest(bundle.manifest());

        prop_assert_eq!(GALLERY_RECORD_LABEL, "_idg");
        prop_assert_eq!(PKARR_MAX_PACKET_BYTES, 1000);
        prop_assert_eq!(ptr.identity(), bundle.identity());

        let encoded = ptr
            .encode()
            .map_err(|e| TestCaseError::fail(format!("encode failed: {e}")))?;
        let decoded = GalleryPkarrPointer::decode(&encoded)
            .map_err(|e| TestCaseError::fail(format!("decode failed: {e}")))?;
        prop_assert_eq!(&decoded, &ptr);
        prop_assert!(check_fetched(&decoded, &bundle).is_ok());
    }

    #[test]
    fn pkarr_signed_pointers_resolve_under_author_key_and_reject_wrong_key(
        seed in 0_u8..128_u8,
        wrong_offset in 1_u8..127_u8,
        name in "[a-z][a-z0-9_-]{1,14}",
        ts in 1_700_000_000_000_000_u64..1_900_000_000_000_000_u64,
    ) {
        let author = SigningKey::from_bytes(&[seed; 32]);
        let wrong = SigningKey::from_bytes(&[seed.wrapping_add(wrong_offset); 32]);
        let bundle = make_bundle(&author, &name, 1, b"pkarr-sign")?;
        let ptr = GalleryPkarrPointer::from_manifest(bundle.manifest());

        let item = sign_pointers(&author, std::slice::from_ref(&ptr), ts)
            .map_err(|e| TestCaseError::fail(format!("sign_pointers failed: {e}")))?;
        let payload = item.to_relay_payload();
        let pubkey = author.verifying_key().to_bytes();
        let (resolved_ts, resolved_ptrs) = resolve_pointers(&pubkey, &payload)
            .map_err(|e| TestCaseError::fail(format!("resolve_pointers failed: {e}")))?;
        prop_assert_eq!(resolved_ts, ts);
        prop_assert_eq!(resolved_ptrs, vec![ptr]);

        let wrong_pubkey = wrong.verifying_key().to_bytes();
        prop_assert!(resolve_pointers(&wrong_pubkey, &payload).is_err());
    }

    #[test]
    fn pkarr_check_fetched_rejects_mismatched_bundle_payload(
        seed in any::<u8>(),
        name in "[a-z][a-z0-9_-]{1,14}",
        version in 1_u64..200_u64,
    ) {
        let author = SigningKey::from_bytes(&[seed; 32]);
        let b1 = make_bundle(&author, &name, version, b"payload-alpha")?;
        let b2 = make_bundle(&author, &name, version, b"payload-beta")?;
        let ptr = GalleryPkarrPointer::from_manifest(b1.manifest());
        prop_assert!(check_fetched(&ptr, &b1).is_ok());
        prop_assert!(check_fetched(&ptr, &b2).is_err());
    }
}
