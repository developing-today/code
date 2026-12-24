#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based tests for `id_store::sidecar_migration` legacy read bridge,
//! consistency evidence, deterministic view conversion, and idempotent CAS migration
//! (slice A9114-snapshot-migration, #10270, #9114, #4405).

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
        0u64..1_000_000,
        0u64..1_000_000,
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
        subject_content_id: ContentId::of_bytes(HashProfile::RawBlake3_256, b"subject-prop")
            .unwrap(),
        namespace_id: "ns/prop".to_owned(),
        tenant_scope: "tenant/prop".to_owned(),
        domain_context: "id.sidecar/v1".to_owned(),
        signer_id: "migrator-prop".to_owned(),
        payload_profile: HashProfile::RawBlake3_256,
        created_at,
    }
}

proptest! {
    #[test]
    fn parse_legacy_double_read_and_attested_round_trip(
        version in any::<u32>(),
        tags in prop::collection::vec(arb_valid_tag("doc-a"), 0..=8),
    ) {
        let doc = LegacyMetaDoc { version, tags };
        let bytes = serde_json::to_vec(&doc).unwrap();
        let parsed = parse_legacy(&bytes).unwrap();
        prop_assert_eq!(&parsed, &doc);

        let digest = legacy_source_digest(&bytes);
        let double_read = LegacySourceView::from_double_read(&bytes, &bytes).unwrap();
        let attested = LegacySourceView::attested(&bytes, &digest).unwrap();
        prop_assert_eq!(&double_read, &attested);
        prop_assert_eq!(double_read.doc(), &doc);
        prop_assert_eq!(double_read.source_digest(), digest);

        // Divergent second read must fail with InconsistentReads.
        let mut modified = bytes.clone();
        modified.push(b' ');
        match LegacySourceView::from_double_read(&bytes, &modified) {
            Err(MigrationError::InconsistentReads { first, second }) => {
                prop_assert_eq!(first, digest);
                prop_assert_eq!(second, legacy_source_digest(&modified));
            }
            other => prop_assert!(false, "expected InconsistentReads, got {other:?}"),
        }

        // Wrong attested digest must fail with DigestMismatch.
        let mut wrong_digest = digest;
        wrong_digest[0] ^= 0xFF;
        match LegacySourceView::attested(&bytes, &wrong_digest) {
            Err(MigrationError::DigestMismatch { expected, actual }) => {
                prop_assert_eq!(expected, wrong_digest);
                prop_assert_eq!(actual, digest);
            }
            other => prop_assert!(false, "expected DigestMismatch, got {other:?}"),
        }
    }

    #[test]
    fn inconsistent_tag_created_after_modified_is_rejected(
        modified_at in 0u64..1_000_000,
        excess in 1u64..10_000,
    ) {
        let doc = LegacyMetaDoc {
            version: 1,
            tags: vec![LegacyMetaTag {
                subject: "doc-bad".to_owned(),
                key: "author".to_owned(),
                value: Some("alice".to_owned()),
                link: None,
                created_at: modified_at.saturating_add(excess),
                modified_at,
            }],
        };
        let bytes = serde_json::to_vec(&doc).unwrap();
        let err = LegacySourceView::from_double_read(&bytes, &bytes).unwrap_err();
        prop_assert_eq!(err.class(), "inconsistent_source");
        prop_assert!(matches!(err, MigrationError::InconsistentTag { .. }), "expected InconsistentTag");
    }

    #[test]
    fn subject_view_is_permutation_and_duplicate_invariant(
        tags in prop::collection::vec(arb_valid_tag("doc-perm"), 1..=8),
    ) {
        let doc_a = LegacyMetaDoc {
            version: 1,
            tags: tags.clone(),
        };
        let mut rev_dup = tags;
        rev_dup.reverse();
        rev_dup.extend(doc_a.tags.clone());
        let doc_b = LegacyMetaDoc {
            version: 1,
            tags: rev_dup,
        };

        let bytes_a = serde_json::to_vec(&doc_a).unwrap();
        let bytes_b = serde_json::to_vec(&doc_b).unwrap();
        let view_a = LegacySourceView::from_double_read(&bytes_a, &bytes_a)
            .unwrap()
            .subject_view("doc-perm")
            .unwrap();
        let view_b = LegacySourceView::from_double_read(&bytes_b, &bytes_b)
            .unwrap()
            .subject_view("doc-perm")
            .unwrap();
        prop_assert_eq!(view_a, view_b);

        let absent = LegacySourceView::from_double_read(&bytes_a, &bytes_a)
            .unwrap()
            .subject_view("absent-subject")
            .unwrap_err();
        prop_assert_eq!(absent.class(), "subject_absent");
        prop_assert!(matches!(absent, MigrationError::SubjectAbsent { .. }), "expected SubjectAbsent");
    }

    #[test]
    fn migrate_genesis_is_idempotent_and_advances_on_new_tags(
        tags in prop::collection::vec(arb_valid_tag("doc-mig"), 1..=5),
        extra_val in "[a-z0-9]{1,16}",
        key_seed in prop::array::uniform32(any::<u8>()),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let params = test_params(1_700_000_000_000);

        let doc1 = LegacyMetaDoc {
            version: 1,
            tags: tags.clone(),
        };
        let bytes1 = serde_json::to_vec(&doc1).unwrap();
        let src1 = LegacySourceView::from_double_read(&bytes1, &bytes1).unwrap();

        let (snap0, head0) = match migrate(&src1, "doc-mig", &params, None, &key).unwrap() {
            MigrationOutcome::Advanced {
                snapshot,
                head,
                source_digest,
            } => {
                prop_assert_eq!(head.generation, 0);
                prop_assert_eq!(source_digest, src1.source_digest());
                (snapshot, head)
            }
            MigrationOutcome::AlreadyMigrated { .. } => {
                prop_assert!(false, "genesis migration must advance");
                unreachable!()
            }
        };

        // Re-migrating reversed tags must be idempotent (AlreadyMigrated).
        let mut rev = tags.clone();
        rev.reverse();
        let doc1_rev = LegacyMetaDoc {
            version: 1,
            tags: rev,
        };
        let bytes1_rev = serde_json::to_vec(&doc1_rev).unwrap();
        let src1_rev = LegacySourceView::from_double_read(&bytes1_rev, &bytes1_rev).unwrap();
        match migrate(&src1_rev, "doc-mig", &params, Some((&head0, &snap0)), &key).unwrap() {
            MigrationOutcome::AlreadyMigrated {
                head,
                snapshot_id,
                source_digest,
            } => {
                prop_assert_eq!(head, head0.clone());
                prop_assert_eq!(snapshot_id, head0.snapshot_id);
                prop_assert_eq!(source_digest, src1_rev.source_digest());
            }
            MigrationOutcome::Advanced { .. } => {
                prop_assert!(false, "identical view migration must not advance");
            }
        }

        // Adding a genuinely distinct tag advances generation to 1 with parent = head0.snapshot_id.
        let mut tags2 = tags;
        tags2.push(LegacyMetaTag {
            subject: "doc-mig".to_owned(),
            key: "zz_unique_prop_key".to_owned(),
            value: Some(extra_val),
            link: None,
            created_at: 10,
            modified_at: 20,
        });
        let doc2 = LegacyMetaDoc {
            version: 1,
            tags: tags2,
        };
        let bytes2 = serde_json::to_vec(&doc2).unwrap();
        let src2 = LegacySourceView::from_double_read(&bytes2, &bytes2).unwrap();
        match migrate(&src2, "doc-mig", &params, Some((&head0, &snap0)), &key).unwrap() {
            MigrationOutcome::Advanced { snapshot, head, .. } => {
                prop_assert_eq!(head.generation, 1);
                prop_assert_eq!(snapshot.body.parent_snapshot_id, Some(head0.snapshot_id));
            }
            MigrationOutcome::AlreadyMigrated { .. } => {
                prop_assert!(false, "distinct view migration must advance");
            }
        }
    }

    #[test]
    fn parse_legacy_rejects_unknown_fields(extra_key in "[a-z]{3,12}") {
        prop_assume!(extra_key != "version" && extra_key != "tags");
        let payload = format!(r#"{{"version":1,"tags":[],"{extra_key}":true}}"#);
        let err = parse_legacy(payload.as_bytes()).unwrap_err();
        prop_assert_eq!(err.class(), "malformed_legacy");
        prop_assert!(matches!(err, MigrationError::LegacyJson(_)));
    }
}
