#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit suite for `id_store::sidecar_migration`.
//!
//! Verifies legacy JSON parsing, double-read and attested source-view evidence,
//! timestamp consistency rejection, permutation-invariant deduplicated
//! `subject_view`, and idempotent/advancing `migrate` semantics.

use ed25519_dalek::SigningKey;
use id_core::id_shape::{ContentId, HashProfile};
use id_store::sidecar_migration::{
    LegacyMetaDoc, LegacyMetaLink, LegacyMetaTag, LegacySourceView, MigrationError,
    MigrationOutcome, MigrationParams, legacy_source_digest, migrate, parse_legacy,
};
use proptest::prelude::*;

fn arb_slug() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,16}"
}

fn arb_link() -> impl Strategy<Value = Option<LegacyMetaLink>> {
    prop_oneof![
        Just(None),
        arb_slug().prop_map(|s| Some(LegacyMetaLink::Hash(s))),
        arb_slug().prop_map(|s| Some(LegacyMetaLink::Name(s))),
    ]
}

fn arb_valid_tag(subject: String) -> impl Strategy<Value = LegacyMetaTag> {
    (
        arb_slug(),
        prop::option::of(arb_slug()),
        arb_link(),
        0u64..=1_000_000u64,
        0u64..=1_000_000u64,
    )
        .prop_map(move |(key, value, link, created, delta)| LegacyMetaTag {
            subject: subject.clone(),
            key,
            value,
            link,
            created_at: created,
            modified_at: created.saturating_add(delta),
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn legacy_parse_and_evidence_constructors_roundtrip_and_reject_mismatches(
        version in 1u32..=10u32,
        tags in prop::collection::vec(arb_valid_tag("doc.md".to_owned()), 1..=6),
    ) {
        let doc = LegacyMetaDoc { version, tags };
        let bytes = serde_json::to_vec(&doc).unwrap();
        let digest = legacy_source_digest(&bytes);

        prop_assert_eq!(parse_legacy(&bytes), Ok(doc.clone()));

        let via_double = LegacySourceView::from_double_read(&bytes, &bytes).unwrap();
        prop_assert_eq!(via_double.doc(), &doc);
        prop_assert_eq!(via_double.source_digest(), digest);

        let via_attested = LegacySourceView::attested(&bytes, &digest).unwrap();
        prop_assert_eq!(via_attested, via_double);

        // Divergent second read must fail with InconsistentReads.
        let mut altered = bytes.clone();
        altered.push(b' ');
        let err_reads = LegacySourceView::from_double_read(&bytes, &altered).unwrap_err();
        prop_assert!(matches!(err_reads, MigrationError::InconsistentReads { .. }), "expected MigrationError::InconsistentReads");
        prop_assert_eq!(err_reads.class(), "inconsistent_source");

        // Wrong attested digest must fail with DigestMismatch.
        let mut wrong_digest = digest;
        wrong_digest[0] ^= 0x01;
        let err_digest = LegacySourceView::attested(&bytes, &wrong_digest).unwrap_err();
        prop_assert!(matches!(err_digest, MigrationError::DigestMismatch { .. }), "expected MigrationError::DigestMismatch");
        prop_assert_eq!(err_digest.class(), "digest_mismatch");
    }

    #[test]
    fn inconsistent_timestamps_rejected_by_source_view(
        modified in 0u64..=1_000_000u64,
        excess in 1u64..=10_000u64,
        key in arb_slug(),
    ) {
        let doc = LegacyMetaDoc {
            version: 1,
            tags: vec![LegacyMetaTag {
                subject: "bad.md".to_owned(),
                key,
                value: None,
                link: None,
                created_at: modified.saturating_add(excess),
                modified_at: modified,
            }],
        };
        let bytes = serde_json::to_vec(&doc).unwrap();
        let digest = legacy_source_digest(&bytes);

        // parse_legacy is a read bridge only and accepts the JSON shape.
        prop_assert_eq!(parse_legacy(&bytes), Ok(doc));

        // Source views refuse internally inconsistent timestamps.
        let err_double = LegacySourceView::from_double_read(&bytes, &bytes).unwrap_err();
        prop_assert!(matches!(err_double, MigrationError::InconsistentTag { .. }), "expected MigrationError::InconsistentTag");
        prop_assert_eq!(err_double.class(), "inconsistent_source");

        let err_att = LegacySourceView::attested(&bytes, &digest).unwrap_err();
        prop_assert!(matches!(err_att, MigrationError::InconsistentTag { .. }), "expected MigrationError::InconsistentTag");
    }

    #[test]
    fn subject_view_is_permutation_invariant_and_deduplicates(
        tags in prop::collection::vec(arb_valid_tag("note.md".to_owned()), 1..=8),
    ) {
        let doc_a = LegacyMetaDoc {
            version: 1,
            tags: tags.clone(),
        };
        let mut rev_tags = tags.clone();
        rev_tags.reverse();
        if let Some(first) = tags.first() {
            rev_tags.push(first.clone());
        }
        let doc_b = LegacyMetaDoc {
            version: 1,
            tags: rev_tags,
        };

        let bytes_a = serde_json::to_vec(&doc_a).unwrap();
        let bytes_b = serde_json::to_vec(&doc_b).unwrap();
        let view_a = LegacySourceView::from_double_read(&bytes_a, &bytes_a).unwrap();
        let view_b = LegacySourceView::from_double_read(&bytes_b, &bytes_b).unwrap();

        prop_assert_eq!(
            view_a.subject_view("note.md").unwrap(),
            view_b.subject_view("note.md").unwrap()
        );

        let absent = view_a.subject_view("missing.md").unwrap_err();
        prop_assert!(matches!(absent, MigrationError::SubjectAbsent { .. }), "expected MigrationError::SubjectAbsent");
        prop_assert_eq!(absent.class(), "subject_absent");
    }

    #[test]
    fn migrate_genesis_is_idempotent_and_advances_on_new_tag(
        key_bytes in prop::array::uniform32(any::<u8>()),
        subject_digest in prop::array::uniform32(any::<u8>()),
        tag1 in arb_valid_tag("item.md".to_owned()),
    ) {
        let signing_key = SigningKey::from_bytes(&key_bytes);
        let params = MigrationParams {
            subject_content_id: ContentId::new(HashProfile::RawBlake3_256, subject_digest),
            namespace_id: "ns-main".to_owned(),
            tenant_scope: "tenant-1".to_owned(),
            domain_context: "id.sidecar/v1".to_owned(),
            signer_id: "migrator".to_owned(),
            payload_profile: HashProfile::RawBlake3_256,
            created_at: 1_700_000_000_000,
        };

        let doc1 = LegacyMetaDoc {
            version: 1,
            tags: vec![tag1.clone()],
        };
        let bytes1 = serde_json::to_vec(&doc1).unwrap();
        let source1 = LegacySourceView::from_double_read(&bytes1, &bytes1).unwrap();

        let outcome1 = migrate(&source1, "item.md", &params, None, &signing_key).unwrap();
        let (snap1, head1) = match outcome1 {
            MigrationOutcome::Advanced {
                snapshot,
                head,
                source_digest,
            } => {
                prop_assert_eq!(head.generation, 0);
                prop_assert_eq!(source_digest, source1.source_digest());
                (snapshot, head)
            }
            MigrationOutcome::AlreadyMigrated { .. } => {
                prop_assert!(false, "genesis migration must advance");
                unreachable!()
            }
        };

        // Re-migrating identical view is idempotent.
        let outcome_idem = migrate(
            &source1,
            "item.md",
            &params,
            Some((&head1, &snap1)),
            &signing_key,
        )
        .unwrap();
        prop_assert_eq!(
            outcome_idem,
            MigrationOutcome::AlreadyMigrated {
                head: head1.clone(),
                snapshot_id: head1.snapshot_id,
                source_digest: source1.source_digest(),
            }
        );

        // Adding a genuinely distinct tag advances the head to generation 1.
        let mut tag2 = tag1;
        tag2.key.push_str("_extra");
        let doc2 = LegacyMetaDoc {
            version: 1,
            tags: vec![doc1.tags[0].clone(), tag2],
        };
        let bytes2 = serde_json::to_vec(&doc2).unwrap();
        let source2 = LegacySourceView::from_double_read(&bytes2, &bytes2).unwrap();

        let outcome2 = migrate(
            &source2,
            "item.md",
            &params,
            Some((&head1, &snap1)),
            &signing_key,
        )
        .unwrap();
        match outcome2 {
            MigrationOutcome::Advanced {
                head: head2,
                source_digest,
                ..
            } => {
                prop_assert_eq!(head2.generation, 1);
                prop_assert_eq!(source_digest, source2.source_digest());
            }
            MigrationOutcome::AlreadyMigrated { .. } => {
                prop_assert!(false, "modified view must advance head");
            }
        }
    }
}
