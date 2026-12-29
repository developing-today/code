//! Integration regression tests for `id_store::migration_record` (Refs #22585).

use std::collections::BTreeMap;

use anyhow::Result;
use id_store::migration_record::{
    MigrationRecord, MigrationRecordError, PropertyOutcome, PropertyRecord, SourceReference,
    digest_hex,
};

fn sample_properties(outcome_second: PropertyOutcome) -> Vec<PropertyRecord> {
    vec![
        PropertyRecord {
            name: String::from("cell_order"),
            outcome: PropertyOutcome::Preserved,
            evidence: String::from("order hash matched"),
            source_value_digest: Some(digest_hex(b"cells-v1")),
            result_value_digest: Some(digest_hex(b"cells-v1")),
        },
        PropertyRecord {
            name: String::from("timezone"),
            outcome: outcome_second,
            evidence: String::from("checked ISO-8601 offsets"),
            source_value_digest: None,
            result_value_digest: None,
        },
    ]
}

fn sample_source(authorized: bool) -> SourceReference {
    let mut private_fields = BTreeMap::new();
    private_fields.insert(
        String::from("owner_email"),
        String::from("secret@example.org"),
    );
    SourceReference {
        source_id: String::from("src-doc-99"),
        authorized,
        title: Some(String::from("Private Notebook")),
        private_fields,
    }
}

#[test]
fn source_reference_reader_view_redacts_when_unauthorized() {
    let allowed = sample_source(true).reader_view();
    assert_eq!(allowed.source_id, "src-doc-99");
    assert_eq!(allowed.title.as_deref(), Some("Private Notebook"));
    assert_eq!(allowed.private_fields.len(), 1);

    let denied = sample_source(false).reader_view();
    assert_eq!(denied.source_id, "src-doc-99");
    assert_eq!(denied.title, None);
    assert!(denied.private_fields.is_empty());
}

#[test]
fn migration_record_validates_provenance_digests_and_duplicates() -> Result<()> {
    let mut rec = MigrationRecord::new(
        String::from("mig-1"),
        b"original-bytes".to_vec(),
        b"result-bytes".to_vec(),
        String::from("nb/v1"),
        String::from("md/v1"),
        String::from("nb2md"),
        String::from("0.2.0"),
        BTreeMap::new(),
        1_735_400_000,
        sample_properties(PropertyOutcome::Preserved),
        sample_source(true),
    )?;
    assert!(rec.traces_result(&digest_hex(b"result-bytes")));
    assert!(!rec.traces_result(&digest_hex(b"other-bytes")));

    // Tampering with result_bytes triggers DigestMismatch.
    rec.result_bytes = b"mutated".to_vec();
    assert_eq!(
        rec.validate(),
        Err(MigrationRecordError::DigestMismatch("result"))
    );

    // Duplicate properties and empty property lists are rejected.
    let dup_props = vec![
        PropertyRecord {
            name: String::from("cell_order"),
            outcome: PropertyOutcome::Preserved,
            evidence: String::from("a"),
            source_value_digest: None,
            result_value_digest: None,
        },
        PropertyRecord {
            name: String::from("cell_order"),
            outcome: PropertyOutcome::Lost,
            evidence: String::from("b"),
            source_value_digest: None,
            result_value_digest: None,
        },
    ];
    assert_eq!(
        MigrationRecord::new(
            String::from("mig-dup"),
            b"orig".to_vec(),
            b"res".to_vec(),
            String::from("nb/v1"),
            String::from("md/v1"),
            String::from("nb2md"),
            String::from("0.2.0"),
            BTreeMap::new(),
            1_735_400_000,
            dup_props,
            sample_source(false),
        ),
        Err(MigrationRecordError::DuplicateProperty(String::from(
            "cell_order"
        )))
    );

    assert_eq!(
        MigrationRecord::new(
            String::from("mig-empty"),
            b"orig".to_vec(),
            b"res".to_vec(),
            String::from("nb/v1"),
            String::from("md/v1"),
            String::from("nb2md"),
            String::from("0.2.0"),
            BTreeMap::new(),
            1_735_400_000,
            Vec::new(),
            sample_source(false),
        ),
        Err(MigrationRecordError::NoProperties)
    );
    Ok(())
}

#[test]
fn compare_normalized_checks_semantic_equivalence_without_claiming_pixel_identity() -> Result<()> {
    let left = MigrationRecord::new(
        String::from("mig-a"),
        b"orig-a".to_vec(),
        b"result-bytes-host-a".to_vec(),
        String::from("nb/v1"),
        String::from("md/v1"),
        String::from("nb2md"),
        String::from("1.0"),
        BTreeMap::new(),
        1_735_400_000,
        sample_properties(PropertyOutcome::Preserved),
        sample_source(true),
    )?;
    let right_same = MigrationRecord::new(
        String::from("mig-b"),
        b"orig-a".to_vec(),
        b"different-byte-layout-host-b".to_vec(),
        String::from("nb/v1"),
        String::from("md/v1"),
        String::from("nb2md"),
        String::from("1.1"),
        BTreeMap::new(),
        1_735_400_010,
        sample_properties(PropertyOutcome::Preserved),
        sample_source(true),
    )?;

    let eq_cmp = left.compare_normalized(&right_same);
    assert!(eq_cmp.equivalent);
    assert!(!eq_cmp.claims_pixel_identity);
    assert!(eq_cmp.profiles_match);
    assert!(eq_cmp.differences.is_empty());

    let right_lossy = MigrationRecord::new(
        String::from("mig-c"),
        b"orig-a".to_vec(),
        b"result-c".to_vec(),
        String::from("nb/v1"),
        String::from("md/v1"),
        String::from("nb2md"),
        String::from("1.1"),
        BTreeMap::new(),
        1_735_400_020,
        sample_properties(PropertyOutcome::Lost),
        sample_source(true),
    )?;
    let diff_cmp = left.compare_normalized(&right_lossy);
    assert!(!diff_cmp.equivalent);
    assert_eq!(diff_cmp.differences.len(), 1);
    assert_eq!(diff_cmp.differences[0].property, "timezone");
    assert_eq!(
        diff_cmp.differences[0].left,
        Some(PropertyOutcome::Preserved)
    );
    assert_eq!(diff_cmp.differences[0].right, Some(PropertyOutcome::Lost));
    Ok(())
}
