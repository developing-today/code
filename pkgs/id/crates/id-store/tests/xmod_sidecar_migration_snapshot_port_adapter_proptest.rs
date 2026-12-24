//! Cross-module property-based integration tests covering `sidecar_migration`,
//! `sidecar_snapshot`, and `port_adapter`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use proptest::prelude::*;

use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_store::port_adapter::{
    AtomicScope, CommitAmbiguity, CommitOutcome, RetryRule, TXN_MULTI_RECORD, TXN_WHOLE_DATABASE,
    redb_profile, turso_profile,
};
use id_store::sidecar_migration::{
    LegacyMetaDoc, LegacyMetaLink, LegacyMetaTag, LegacySourceView, MigrationError,
    MigrationOutcome, MigrationParams, legacy_source_digest, migrate,
};
use id_store::sidecar_snapshot::{
    SidecarEnvelopeV1, SidecarError, SidecarHeadV1, decode_view, encode_view, snapshot_file_name,
};

fn params_for(subject: &str, created_at: u64) -> MigrationParams {
    MigrationParams {
        subject_content_id: ContentId::of_bytes(HashProfile::RawBlake3_256, subject.as_bytes())
            .unwrap(),
        namespace_id: "ns/run23".to_owned(),
        tenant_scope: "tenant/run23".to_owned(),
        domain_context: "id.sidecar/v1".to_owned(),
        signer_id: "producer-run23".to_owned(),
        payload_profile: HashProfile::RawBlake3_256,
        created_at,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn sidecar_migration_double_read_attested_idempotence_and_generation_advance(
        subject in "[a-z0-9_-]{2,16}\\.md",
        val1 in "[a-zA-Z0-9_-]{1,24}",
        val2 in "[a-zA-Z0-9_-]{1,24}",
        target in "[a-z0-9/_-]{2,20}",
        ts in 1_700_000_000u64..1_800_000_000u64,
        key_seed in 1u8..200u8,
    ) {
        prop_assume!(val1 != val2);
        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let params = params_for(&subject, ts * 1_000);

        let doc_v1 = LegacyMetaDoc {
            version: 1,
            tags: vec![
                LegacyMetaTag {
                    subject: subject.clone(),
                    key: "category".to_owned(),
                    value: Some(val1),
                    link: None,
                    created_at: ts,
                    modified_at: ts,
                },
                LegacyMetaTag {
                    subject: subject.clone(),
                    key: "related".to_owned(),
                    value: None,
                    link: Some(LegacyMetaLink::Name(target)),
                    created_at: ts,
                    modified_at: ts,
                },
            ],
        };
        let bytes_v1 = serde_json::to_vec(&doc_v1).unwrap();
        let digest_v1 = legacy_source_digest(&bytes_v1);

        // Divergent double read must be refused with InconsistentReads.
        let mut mutated = bytes_v1.clone();
        mutated.push(b' ');
        prop_assert!(matches!(
            LegacySourceView::from_double_read(&bytes_v1, &mutated),
            Err(MigrationError::InconsistentReads { .. })
        ), "assertion failed");

        // Attested digest mismatch must be refused with DigestMismatch.
        let mut bad_digest = digest_v1;
        bad_digest[0] ^= 0x01;
        prop_assert!(matches!(
            LegacySourceView::attested(&bytes_v1, &bad_digest),
            Err(MigrationError::DigestMismatch { .. })
        ), "assertion failed");

        let view_v1 = LegacySourceView::from_double_read(&bytes_v1, &bytes_v1).unwrap();
        prop_assert_eq!(view_v1.source_digest(), digest_v1);

        // Genesis migration advances to generation 0 and verifies cleanly.
        let (snap0, head0) = match migrate(&view_v1, &subject, &params, None, &key).unwrap() {
            MigrationOutcome::Advanced {
                snapshot,
                head,
                source_digest,
            } => {
                prop_assert_eq!(source_digest, digest_v1);
                (snapshot, head)
            }
            MigrationOutcome::AlreadyMigrated { .. } => {
                prop_assert!(false, "genesis migration must advance");
                unreachable!()
            }
        };
        prop_assert_eq!(head0.generation, 0);
        prop_assert!(snap0.verify(&ProfileDispatch::default()).is_ok(), "assertion failed");
        prop_assert!(head0.verify().is_ok(), "assertion failed");

        // Re-migrating identical source is idempotent (AlreadyMigrated).
        match migrate(&view_v1, &subject, &params, Some((&head0, &snap0)), &key).unwrap() {
            MigrationOutcome::AlreadyMigrated {
                head,
                snapshot_id,
                source_digest,
            } => {
                prop_assert_eq!(head, head0);
                prop_assert_eq!(snapshot_id, snap0.snapshot_id().unwrap());
                prop_assert_eq!(source_digest, digest_v1);
            }
            MigrationOutcome::Advanced { .. } => {
                prop_assert!(false, "unchanged source must not advance head");
            }
        }

        // Updating a tag advances head to generation 1 with exact parent linkage.
        let mut doc_v2 = doc_v1;
        doc_v2.tags[0].value = Some(val2);
        doc_v2.tags[0].modified_at = ts + 10;
        let bytes_v2 = serde_json::to_vec(&doc_v2).unwrap();
        let view_v2 = LegacySourceView::attested(&bytes_v2, &legacy_source_digest(&bytes_v2)).unwrap();

        match migrate(&view_v2, &subject, &params, Some((&head0, &snap0)), &key).unwrap() {
            MigrationOutcome::Advanced { snapshot, head, .. } => {
                prop_assert_eq!(head.generation, 1);
                prop_assert_eq!(snapshot.body.generation, 1);
                prop_assert_eq!(snapshot.body.parent_snapshot_id, Some(snap0.snapshot_id().unwrap()));
                prop_assert!(snapshot.verify(&ProfileDispatch::default()).is_ok(), "assertion failed");
                prop_assert!(head.verify().is_ok(), "assertion failed");
            }
            MigrationOutcome::AlreadyMigrated { .. } => {
                prop_assert!(false, "changed view must advance head");
            }
        }
    }

    #[test]
    fn sidecar_snapshot_cbor_roundtrip_filename_and_tamper_rejection(
        subject in "[a-z0-9_-]{2,16}\\.txt",
        tag_val in "[a-zA-Z0-9_-]{1,24}",
        ts in 1_700_000_000u64..1_800_000_000u64,
        key_seed in 1u8..200u8,
    ) {
        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let params = params_for(&subject, ts * 1_000);
        let doc = LegacyMetaDoc {
            version: 1,
            tags: vec![LegacyMetaTag {
                subject: subject.clone(),
                key: "author".to_owned(),
                value: Some(tag_val),
                link: None,
                created_at: ts,
                modified_at: ts,
            }],
        };
        let bytes = serde_json::to_vec(&doc).unwrap();
        let source = LegacySourceView::from_double_read(&bytes, &bytes).unwrap();
        let (snap, head) = match migrate(&source, &subject, &params, None, &key).unwrap() {
            MigrationOutcome::Advanced { snapshot, head, .. } => (snapshot, head),
            MigrationOutcome::AlreadyMigrated { .. } => unreachable!(),
        };

        // Envelope and head canonical CBOR round-trip.
        let snap_bytes = snap.canonical_bytes().unwrap();
        let snap_rt = SidecarEnvelopeV1::decode(&snap_bytes).unwrap();
        prop_assert_eq!(&snap_rt, &snap);
        prop_assert!(snap_rt.verify(&ProfileDispatch::default()).is_ok(), "assertion failed");

        let head_bytes = head.canonical_bytes().unwrap();
        let head_rt = SidecarHeadV1::decode(&head_bytes).unwrap();
        prop_assert_eq!(&head_rt, &head);
        prop_assert!(head_rt.verify().is_ok(), "assertion failed");

        // View encode/decode round-trip and snapshot file name determinism.
        let view = snap.view().unwrap();
        let reencoded = encode_view(&view).unwrap();
        prop_assert_eq!(decode_view(&reencoded).unwrap(), view);
        let id = snap.snapshot_id().unwrap();
        prop_assert_eq!(snapshot_file_name(&id), snapshot_file_name(&id));

        // Tampering with signature causes BadSignature.
        let mut tampered = snap;
        tampered.signature[0] ^= 0x80;
        prop_assert_eq!(
            tampered.verify(&ProfileDispatch::default()),
            Err(SidecarError::BadSignature)
        );
    }

    #[test]
    fn port_adapter_profiles_atomic_scope_policy_and_outcome_resolution(
        policy_a in "[a-z0-9._-]{3,16}",
        policy_b in "[a-z0-9._-]{3,16}",
        condition_met in any::<bool>(),
    ) {
        prop_assume!(policy_a != policy_b);

        let redb = redb_profile();
        let turso = turso_profile();

        // Scope capabilities.
        prop_assert_eq!(AtomicScope::SingleRecord.required_capability(), None);
        prop_assert_eq!(
            AtomicScope::SingleNamespace.required_capability(),
            Some(TXN_MULTI_RECORD)
        );
        prop_assert_eq!(
            AtomicScope::WholeDatabase.required_capability(),
            Some(TXN_WHOLE_DATABASE)
        );

        // Local redb vs remote turso declarations.
        prop_assert!(redb.is_local(), "assertion failed");
        prop_assert!(!turso.is_local(), "assertion failed");
        prop_assert_eq!(redb.atomic_scope(), AtomicScope::WholeDatabase);
        prop_assert_eq!(redb.commit_ambiguity(), CommitAmbiguity::Definitive);
        prop_assert_eq!(redb.retry_rule(), RetryRule::RetryAsNewOperation);

        prop_assert_eq!(turso.atomic_scope(), AtomicScope::SingleNamespace);
        prop_assert_eq!(turso.commit_ambiguity(), CommitAmbiguity::UnknownUntilReadback);
        prop_assert_eq!(turso.retry_rule(), RetryRule::ReadbackBeforeRetry);
        prop_assert!(turso.conditional_atomic_scope().is_some(), "assertion failed");

        // WholeDatabase commit on turso depends on interactive-session condition_met.
        prop_assert!(redb.check_commit(AtomicScope::WholeDatabase, condition_met).is_ok(), "assertion failed");
        prop_assert_eq!(
            turso.check_commit(AtomicScope::WholeDatabase, condition_met).is_ok(),
            condition_met
        );

        // Write policy enforcement on local adapter is fail-closed unless declared.
        prop_assert!(redb.check_write_policy(&policy_a).is_err(), "assertion failed");
        let redb_with_policy = redb.with_enforced_write_policies([policy_a.clone(), policy_a.clone()]);
        prop_assert_eq!(redb_with_policy.enforced_write_policies().len(), 1);
        prop_assert!(redb_with_policy.check_write_policy(&policy_a).is_ok(), "assertion failed");
        prop_assert!(redb_with_policy.check_write_policy(&policy_b).is_err(), "assertion failed");

        // Outcome resolution under UnknownUntilReadback vs Definitive.
        prop_assert_eq!(
            turso.resolve_outcome(CommitOutcome::Unknown, Some(true)),
            CommitOutcome::Committed
        );
        prop_assert_eq!(
            turso.resolve_outcome(CommitOutcome::Unknown, Some(false)),
            CommitOutcome::NotCommitted
        );
        prop_assert_eq!(
            turso.resolve_outcome(CommitOutcome::Unknown, None),
            CommitOutcome::Unknown
        );
        prop_assert_eq!(
            redb_with_policy.resolve_outcome(CommitOutcome::NotCommitted, Some(true)),
            CommitOutcome::NotCommitted
        );
    }
}
