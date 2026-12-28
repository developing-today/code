#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived table tests for `id_core::graph::schema_lineage`.
//!
//! Covers deterministic schema preimage and content-id derivation,
//! version succession chains, `Derivative` validation and canonical CBOR
//! payload round-trips, `WatchRegistry` fan-out filtering, and
//! `WritePipeline` validation-before-admission behavior.

use std::collections::BTreeMap;

use id_core::graph::external_write::{
    AdmitOutcome, FieldSpec, FieldType, SchemaDef, SchemaRegistry, Submission, ValidateError,
    Value as FieldValue,
};
use id_core::graph::schema_lineage::{
    DERIVATIVE_DOMAIN, DERIVATIVE_PROFILE, Derivative, LINEAGE_PROFILE, LINEAGE_VERSION,
    LineageError, MAX_MIGRATION_BYTES, Notification, SubmitError, WatchRegistry, WritePipeline,
    schema_id, schema_preimage, submission_bytes, submission_digest, succession,
};
use id_core::id_shape::ContentId;

fn make_def(type_name: &str, version: u32, fields: &[(&str, FieldType, bool)]) -> SchemaDef {
    SchemaDef {
        type_name: type_name.to_owned(),
        version,
        fields: fields
            .iter()
            .map(|(name, ty, required)| FieldSpec {
                name: (*name).to_owned(),
                ty: *ty,
                required: *required,
            })
            .collect(),
    }
}

fn make_cid(seed: u8) -> ContentId {
    ContentId::new(LINEAGE_PROFILE, [seed; 32])
}

#[test]
fn spec_table_schema_preimage_id_and_succession_determinism() {
    assert_eq!(LINEAGE_VERSION, 1);
    assert_eq!(MAX_MIGRATION_BYTES, 128);
    assert!(!DERIVATIVE_DOMAIN.is_empty());
    assert!(!DERIVATIVE_PROFILE.is_empty());

    let def_a = make_def(
        "note.post",
        1,
        &[
            ("title", FieldType::Text, true),
            ("body", FieldType::Text, false),
        ],
    );
    let def_b = make_def(
        "note.post",
        1,
        &[
            ("body", FieldType::Text, false),
            ("title", FieldType::Text, true),
        ],
    );
    let def_v2 = make_def(
        "note.post",
        2,
        &[
            ("body", FieldType::Text, false),
            ("title", FieldType::Text, true),
            ("pinned", FieldType::Bool, false),
        ],
    );

    assert_eq!(
        schema_preimage(&def_a).unwrap(),
        schema_preimage(&def_b).unwrap(),
        "field ordering must canonicalize identically"
    );
    assert_eq!(schema_id(&def_a).unwrap(), schema_id(&def_b).unwrap());
    assert_ne!(schema_id(&def_a).unwrap(), schema_id(&def_v2).unwrap());

    let mut registry = SchemaRegistry::new();
    registry.register(def_a.clone()).unwrap();
    registry.register(def_v2.clone()).unwrap();

    let chain = succession(&registry, "note.post").unwrap();
    assert_eq!(chain.len(), 1);
    assert_eq!(chain[0].type_name, "note.post");
    assert_eq!(chain[0].from_version, 1);
    assert_eq!(chain[0].to_version, 2);
    assert_eq!(chain[0].from, schema_id(&def_a).unwrap());
    assert_eq!(chain[0].to, schema_id(&def_v2).unwrap());

    let missing = succession(&registry, "note.unknown").unwrap();
    assert!(missing.is_empty());
}

#[test]
fn spec_table_derivative_construction_and_payload_roundtrip() {
    let mut registry = SchemaRegistry::new();
    registry
        .register(make_def(
            "note.post",
            1,
            &[("title", FieldType::Text, true)],
        ))
        .unwrap();
    registry
        .register(make_def(
            "note.article",
            1,
            &[("headline", FieldType::Text, true)],
        ))
        .unwrap();

    let src_rec = make_cid(0x10);
    let dst_rec = make_cid(0x20);
    let migrator_key = [0x33; 32];

    let too_long = "m".repeat(MAX_MIGRATION_BYTES + 1);
    let err_cases: [(&str, (&str, u32), (&str, u32), &str, LineageError); 4] = [
        (
            "same_type_rejected",
            ("note.post", 1),
            ("note.post", 1),
            "noop.v1",
            LineageError::SameType("note.post".to_owned()),
        ),
        (
            "empty_migration_rejected",
            ("note.post", 1),
            ("note.article", 1),
            "",
            LineageError::BadMigration,
        ),
        (
            "overlong_migration_rejected",
            ("note.post", 1),
            ("note.article", 1),
            too_long.as_str(),
            LineageError::BadMigration,
        ),
        (
            "unknown_target_schema_rejected",
            ("note.post", 1),
            ("note.missing", 1),
            "note.post-to-missing.v1",
            LineageError::UnknownSchema {
                type_name: "note.missing".to_owned(),
                version: 1,
            },
        ),
    ];

    for (name, src, dst, mig, expected) in err_cases {
        let err = Derivative::new(&registry, src, src_rec, dst, dst_rec, mig, migrator_key)
            .unwrap_err();
        assert_eq!(err, expected, "case {name}");
    }

    let ok = Derivative::new(
        &registry,
        ("note.post", 1),
        src_rec,
        ("note.article", 1),
        dst_rec,
        "note.post-to-article.v1",
        migrator_key,
    )
    .unwrap();
    let payload = ok.payload_bytes().unwrap();
    let decoded = Derivative::from_payload(&payload).unwrap();
    assert_eq!(decoded, ok);

    assert!(matches!(
        Derivative::from_payload(&[0xFF]),
        Err(LineageError::Malformed(_))
    ));
}

#[test]
fn spec_table_watch_registry_and_write_pipeline() {
    let mut pipeline = WritePipeline::new();
    pipeline
        .registry
        .register(make_def(
            "note.post",
            1,
            &[
                ("title", FieldType::Text, true),
                ("views", FieldType::Int, false),
            ],
        ))
        .unwrap();

    assert!(pipeline.watches.watch(20, "note.post"));
    assert!(!pipeline.watches.watch(20, "note.post"));
    assert!(pipeline.watches.watch(10, "note.post"));
    assert!(pipeline.watches.watch(99, "note.other"));

    let mut fields = BTreeMap::new();
    fields.insert("title".to_owned(), FieldValue::Text("hello".to_owned()));
    fields.insert("views".to_owned(), FieldValue::Int(7));
    let sub = Submission {
        type_name: "note.post".to_owned(),
        version: 1,
        fields,
    };

    let bytes = submission_bytes(&sub).unwrap();
    assert!(!bytes.is_empty());
    let expected_digest = submission_digest(&sub).unwrap();

    let first = pipeline.submit(&sub, "idem-1", 1).unwrap();
    assert_eq!(first.outcome, AdmitOutcome::Admitted(1));
    assert_eq!(first.digest, expected_digest);
    assert_eq!(
        first.notifications,
        vec![
            Notification {
                watcher: 10,
                type_name: "note.post".to_owned(),
                version: 1,
                seq: 1,
            },
            Notification {
                watcher: 20,
                type_name: "note.post".to_owned(),
                version: 1,
                seq: 1,
            },
        ]
    );

    let dup = pipeline.submit(&sub, "idem-1", 1).unwrap();
    assert_eq!(dup.outcome, AdmitOutcome::Duplicate(1));
    assert!(dup.notifications.is_empty());

    let bad = Submission {
        type_name: "note.post".to_owned(),
        version: 1,
        fields: BTreeMap::new(),
    };
    let err = pipeline.submit(&bad, "idem-bad", 1).unwrap_err();
    assert_eq!(
        err,
        SubmitError::Invalid(ValidateError::MissingRequired("title".to_owned()))
    );

    let mut empty_watches = WatchRegistry::new();
    assert!(!empty_watches.unwatch(10, "note.post"));
    assert!(pipeline.watches.unwatch(10, "note.post"));
    assert!(!pipeline.watches.unwatch(10, "note.post"));
}
