#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based audit tests for `id_store::sidecar_migration` (run 073204).
//!
//! Covers double-read and attested consistency evidence, timestamp inconsistency
//! rejection, tag permutation/deduplication invariance, unknown-field rejection,
//! and genesis -> idempotent -> advancing CAS migration lifecycles.
//!
//! Refs #10270, #9114, #20785.

use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId, HashProfile};
use id_store::sidecar_migration::{
    LegacyMetaDoc, LegacyMetaLink, LegacyMetaTag, LegacySourceView, MigrationError,
    MigrationOutcome, MigrationParams, legacy_source_digest, migrate, parse_legacy,
};
use proptest::prelude::*;

fn arb_link() -> impl Strategy<Value = Option<LegacyMetaLink>> {
    prop_oneof![
        Just(None),
        "[0-9a-f]{8,32}".prop_map(|h| Some(LegacyMetaLink::Hash(h))),
        "[a-zA-Z0-9._/-]{1,24}".prop_map(|n| Some(LegacyMetaLink::Name(n))),
    ]
}

fn arb_valid_tag(subject: &'static str) -> impl Strategy<Value = LegacyMetaTag> {
    (
        "[a-z][a-z0-9_-]{0,12}",
        prop::option::of("[a-zA-Z0-9 _.-]{0,24}"),
        arb_link(),
        0u64..10_000_000,
        0u64..10_000_000,
    )
        .prop_map(move |(key, value, link, created_at, delta)| LegacyMetaTag {
            subject: subject.to_owned(),
            key,
            value,
            link,
            created_at,
            modified_at: created_at.saturating_add(delta),
        })
}

fn test_params(created_at: u64) -> MigrationParams {
    MigrationParams {
        subject_content_id: ContentId::of_bytes(HashProfile::RawBlake3_256, b"audit-073204-subj")
            .unwrap(),
        namespace_id: "ns/audit-073204".to_owned(),
        tenant_scope: "tenant/audit-073204".to_owned(),
        domain_context: "id.sidecar/v1".to_owned(),
        signer_id: "migrator-audit-073204".to_owned(),
        payload_profile: HashProfile::RawBlake3_256,
        created_at,
    }
}

proptest! {
    #[test]
    fn prop_double_read_and_attested_equivalence_and_tamper_detection(
        version in any::<u32>(),
        tags in prop::collection::vec(arb_valid_tag("doc-a.md"), 1..8),
        flip_idx in any::<prop::sample::Index>(),
        digest_byte_idx in 0usize..32,
    ) {
        let doc = LegacyMetaDoc { version, tags };
        let bytes = serde_json::to_vec(&doc).unwrap();
        let digest = legacy_source_digest(&bytes);

        let via_double = LegacySourceView::from_double_read(&bytes, &bytes).unwrap();
        let via_attested = LegacySourceView::attested(&bytes, &digest).unwrap();
        prop_assert_eq!(&via_double, &via_attested);
        prop_assert_eq!(via_double.doc(), &doc);
        prop_assert_eq!(via_double.source_digest(), digest);

        // Single-byte difference between reads must fail with InconsistentReads.
        let mut tampered = bytes.clone();
        let idx = flip_idx.index(tampered.len());
        tampered[idx] ^= 0x01;
        let err_reads = LegacySourceView::from_double_read(&bytes, &tampered).unwrap_err();
        prop_assert_eq!(err_reads.class(), "inconsistent_source");
        let matched = matches!(err_reads, MigrationError::InconsistentReads { .. });
        prop_assert!(matched);

        // Single-bit difference in expected digest must fail with DigestMismatch.
        let mut bad_digest = digest;
        bad_digest[digest_byte_idx] ^= 0x80;
        let err_digest = LegacySourceView::attested(&bytes, &bad_digest).unwrap_err();
        prop_assert_eq!(err_digest.class(), "digest_mismatch");
        let matched = matches!(err_digest, MigrationError::DigestMismatch { .. });
        prop_assert!(matched);
    }

    #[test]
    fn prop_inconsistent_tag_timestamps_rejected(
        subject in "[a-z][a-z0-9._-]{0,12}",
        key in "[a-z][a-z0-9_-]{0,12}",
        modified_at in 0u64..10_000_000,
        delta in 1u64..10_000_000,
    ) {
        let created_at = modified_at.saturating_add(delta);
        let doc = LegacyMetaDoc {
            version: 1,
            tags: vec![LegacyMetaTag {
                subject: subject.clone(),
                key: key.clone(),
                value: Some("v".to_owned()),
                link: None,
                created_at,
                modified_at,
            }],
        };
        let bytes = serde_json::to_vec(&doc).unwrap();
        let digest = legacy_source_digest(&bytes);

        // Read bridge parses without mutating bytes.
        prop_assert_eq!(parse_legacy(&bytes).unwrap(), doc);

        // Source view constructors reject created_at > modified_at.
        for err in [
            LegacySourceView::from_double_read(&bytes, &bytes).unwrap_err(),
            LegacySourceView::attested(&bytes, &digest).unwrap_err(),
        ] {
            prop_assert_eq!(err.class(), "inconsistent_source");
            match err {
                MigrationError::InconsistentTag {
                    subject: s,
                    key: k,
                    ..
                } => {
                    prop_assert_eq!(s, subject.clone());
                    prop_assert_eq!(k, key.clone());
                }
                other => prop_assert!(false, "expected InconsistentTag, got {other:?}"),
            }
        }
    }

    #[test]
    fn prop_subject_view_permutation_dedup_and_absent_subject(
        target_tags in prop::collection::vec(arb_valid_tag("target.md"), 1..6),
        other_tags in prop::collection::vec(arb_valid_tag("other.md"), 0..4),
    ) {
        let mut ordered = target_tags.clone();
        ordered.extend(other_tags.clone());
        let bytes_a = serde_json::to_vec(&LegacyMetaDoc {
            version: 1,
            tags: ordered,
        })
        .unwrap();

        // Reverse and duplicate every target tag, interleaved with other_tags.
        let mut permuted = other_tags;
        for t in target_tags.iter().rev() {
            permuted.push(t.clone());
            permuted.push(t.clone());
        }
        let bytes_b = serde_json::to_vec(&LegacyMetaDoc {
            version: 1,
            tags: permuted,
        })
        .unwrap();

        let view_a = LegacySourceView::from_double_read(&bytes_a, &bytes_a).unwrap();
        let view_b = LegacySourceView::from_double_read(&bytes_b, &bytes_b).unwrap();
        prop_assert_eq!(
            view_a.subject_view("target.md").unwrap(),
            view_b.subject_view("target.md").unwrap()
        );

        let absent = view_a.subject_view("never-present.md").unwrap_err();
        prop_assert_eq!(absent.class(), "subject_absent");
        let matched = matches!(absent, MigrationError::SubjectAbsent { .. });
        prop_assert!(matched);
    }

    #[test]
    fn prop_migrate_genesis_idempotence_and_cas_advance(
        tags_v1 in prop::collection::vec(arb_valid_tag("note.md"), 1..5),
        extra_key in "[a-z][a-z0-9_-]{1,8}",
        extra_val in "[a-z0-9]{1,12}",
        key_seed in any::<[u8; 32]>(),
        created_at in 1u64..1_000_000_000,
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let params = test_params(created_at);

        let bytes_v1 = serde_json::to_vec(&LegacyMetaDoc {
            version: 1,
            tags: tags_v1.clone(),
        })
        .unwrap();
        let src_v1 = LegacySourceView::from_double_read(&bytes_v1, &bytes_v1).unwrap();

        // Genesis migration.
        let (snap0, head0) = match migrate(&src_v1, "note.md", &params, None, &signing_key).unwrap() {
            MigrationOutcome::Advanced {
                snapshot,
                head,
                source_digest,
            } => {
                prop_assert_eq!(head.generation, 0);
                prop_assert_eq!(source_digest, src_v1.source_digest());
                (snapshot, head)
            }
            other => {
                prop_assert!(false, "expected Advanced at genesis, got {other:?}");
                unreachable!();
            }
        };

        // Re-migrating reversed v1 tags must be idempotent (AlreadyMigrated).
        let mut rev_v1 = tags_v1.clone();
        rev_v1.reverse();
        let bytes_rev = serde_json::to_vec(&LegacyMetaDoc {
            version: 1,
            tags: rev_v1,
        })
        .unwrap();
        let src_rev = LegacySourceView::from_double_read(&bytes_rev, &bytes_rev).unwrap();
        let outcome_idem =
            migrate(&src_rev, "note.md", &params, Some((&head0, &snap0)), &signing_key).unwrap();
        match outcome_idem {
            MigrationOutcome::AlreadyMigrated {
                head,
                snapshot_id,
                source_digest,
            } => {
                prop_assert_eq!(head, head0.clone());
                prop_assert_eq!(snapshot_id, head0.snapshot_id);
                prop_assert_eq!(source_digest, src_rev.source_digest());
            }
            other => prop_assert!(false, "expected AlreadyMigrated, got {other:?}"),
        }

        // Adding a distinct tag advances generation by exactly 1.
        let mut tags_v2 = tags_v1;
        tags_v2.push(LegacyMetaTag {
            subject: "note.md".to_owned(),
            key: format!("z_{extra_key}"),
            value: Some(extra_val),
            link: Some(LegacyMetaLink::Name("linked/path.md".to_owned())),
            created_at: 42,
            modified_at: 99,
        });
        let bytes_v2 = serde_json::to_vec(&LegacyMetaDoc {
            version: 1,
            tags: tags_v2,
        })
        .unwrap();
        let src_v2 = LegacySourceView::from_double_read(&bytes_v2, &bytes_v2).unwrap();
        let outcome_adv =
            migrate(&src_v2, "note.md", &params, Some((&head0, &snap0)), &signing_key).unwrap();
        match outcome_adv {
            MigrationOutcome::Advanced {
                snapshot,
                head,
                source_digest,
            } => {
                prop_assert_eq!(head.generation, 1);
                prop_assert_eq!(snapshot.body.parent_snapshot_id, Some(head0.snapshot_id));
                prop_assert_eq!(source_digest, src_v2.source_digest());
            }
            other => prop_assert!(false, "expected Advanced at gen 1, got {other:?}"),
        }
    }

    #[test]
    fn prop_legacy_json_rejects_unknown_fields(
        extra_field in "[a-z][a-z0-9_]{1,10}",
    ) {
        prop_assume!(extra_field != "version" && extra_field != "tags");
        let raw = format!(r#"{{"version":1,"tags":[],"{extra_field}":true}}"#);
        let err = parse_legacy(raw.as_bytes()).unwrap_err();
        prop_assert_eq!(err.class(), "malformed_legacy");
        prop_assert!(matches!(err, MigrationError::LegacyJson(_)));
    }
}
