//! Cross-module property-based tests for `setup_custody`, `setup_journal`,
//! `sidecar_migration`, and `sidecar_snapshot` (Phase 11 Part 1, Refs #4405).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use cbor_core::Value;
use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::hash_profile::ProfileDispatch;
use id_store::setup_custody::FileKeyCustody;
use id_store::setup_journal::{DirGenesisPublisher, GENESIS_RECORD_EXTENSION};
use id_store::sidecar_migration::{
    LegacyMetaDoc, LegacyMetaTag, LegacySourceView, MigrationError, legacy_source_digest,
    parse_legacy,
};
use id_store::sidecar_snapshot::{
    SidecarBodyV1, SidecarEnvelopeV1, SidecarHeadV1, decode_view, encode_view, snapshot_file_name,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn setup_custody_and_journal_paths_are_deterministic(
        identity in any::<[u8; 32]>(),
        filename in "[a-z0-9_-]{1,24}",
    ) {
        let dir = tempfile::tempdir().unwrap();
        let custody_path = dir.path().join(&filename);
        let custody = FileKeyCustody::new(&custody_path);
        prop_assert_eq!(custody.path(), custody_path.as_path());

        let publisher = DirGenesisPublisher::new(dir.path());
        prop_assert_eq!(publisher.dir(), dir.path());
        let rec_path = publisher.record_path(&identity);
        prop_assert_eq!(
            rec_path.extension().and_then(|e| e.to_str()),
            Some(GENESIS_RECORD_EXTENSION)
        );
        prop_assert!(rec_path.starts_with(dir.path()));
    }

    #[test]
    fn sidecar_migration_double_read_and_attested_reject_tampering(
        subject in "[a-z0-9_-]{1,24}",
        key in "[a-z0-9_.-]{1,24}",
        val in "[a-zA-Z0-9 ]{1,32}",
        created_at in 0u64..10_000_000,
        extra in 0u64..10_000_000,
    ) {
        let doc = LegacyMetaDoc {
            version: 1,
            tags: vec![LegacyMetaTag {
                subject: subject.clone(),
                key: key.clone(),
                value: Some(val),
                link: None,
                created_at,
                modified_at: created_at.saturating_add(extra),
            }],
        };
        let bytes = serde_json::to_vec(&doc).unwrap();
        let parsed = parse_legacy(&bytes).unwrap();
        prop_assert_eq!(parsed, doc);

        let digest = legacy_source_digest(&bytes);
        let view_a = LegacySourceView::from_double_read(&bytes, &bytes).unwrap();
        let view_b = LegacySourceView::attested(&bytes, &digest).unwrap();
        prop_assert_eq!(view_a, view_b);

        let mut altered = bytes.clone();
        altered.push(b' ');
        { let __pa = matches!(
            LegacySourceView::from_double_read(&bytes, &altered),
            Err(MigrationError::InconsistentReads { .. })
        ); prop_assert!(__pa); };
        let mut wrong_digest = digest;
        wrong_digest[0] ^= 0xFF;
        { let __pa = matches!(
            LegacySourceView::attested(&bytes, &wrong_digest),
            Err(MigrationError::DigestMismatch { .. })
        ); prop_assert!(__pa); };

        let bad_doc = LegacyMetaDoc {
            version: 1,
            tags: vec![LegacyMetaTag {
                subject,
                key,
                value: None,
                link: None,
                created_at: created_at.saturating_add(extra).saturating_add(1),
                modified_at: created_at,
            }],
        };
        let bad_bytes = serde_json::to_vec(&bad_doc).unwrap();
        { let __pa = matches!(
            LegacySourceView::from_double_read(&bad_bytes, &bad_bytes),
            Err(MigrationError::InconsistentTag { .. })
        ); prop_assert!(__pa); };
    }

    #[test]
    fn sidecar_snapshot_view_envelope_and_genesis_head_roundtrip(
        seed in any::<[u8; 32]>(),
        subject_bytes in prop::collection::vec(any::<u8>(), 1..64),
        k in "[a-z0-9_.-]{1,24}",
        v in "[a-zA-Z0-9 _-]{1,48}",
        created_at in any::<u64>(),
    ) {
        let mut view = BTreeMap::new();
        view.insert(k, Value::TextString(std::borrow::Cow::Owned(v)));
        let payload = encode_view(&view).unwrap();
        prop_assert_eq!(decode_view(&payload).unwrap(), view);

        let signing_key = SigningKey::from_bytes(&seed);
        let subject_id = ContentId::of(HashProfile::RawBlake3_256, &subject_bytes).unwrap();
        let body = SidecarBodyV1::for_payload(
            subject_id,
            "ns-default".to_owned(),
            "tenant-default".to_owned(),
            0,
            None,
            created_at,
            "id.sidecar/v1".to_owned(),
            "signer-1".to_owned(),
            signing_key.verifying_key().to_bytes(),
            HashProfile::RawBlake3_256,
            &payload,
        )
        .unwrap();
        let env = SidecarEnvelopeV1::sign(body, payload, &signing_key).unwrap();
        env.verify(&ProfileDispatch::default()).unwrap();

        let encoded_env = env.canonical_bytes().unwrap();
        let decoded_env = SidecarEnvelopeV1::decode(&encoded_env).unwrap();
        prop_assert_eq!(decoded_env.view().unwrap(), view);

        let snap_id = env.snapshot_id().unwrap();
        let fname = snapshot_file_name(&snap_id);
        prop_assert!(!fname.is_empty());

        let head = SidecarHeadV1::genesis(&env, &signing_key).unwrap();
        head.verify().unwrap();
        let head_bytes = head.canonical_bytes().unwrap();
        let decoded_head = SidecarHeadV1::decode(&head_bytes).unwrap();
        decoded_head.verify().unwrap();
        prop_assert_eq!(decoded_head, head);
    }
}
