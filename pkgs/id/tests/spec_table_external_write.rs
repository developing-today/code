#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived table tests for `id_core::graph::external_write`.
//!
//! Covers schema registration validation and idempotency/conflict rules,
//! submission validation precedence, and epoch-fenced idempotent
//! `AdmissionLedger` outcomes.

use std::collections::BTreeMap;

use id_core::graph::external_write::{
    AdmitOutcome, AdmissionLedger, FieldSpec, FieldType, MAX_NAME_BYTES, MAX_SCHEMA_FIELDS,
    RegisterError, SchemaDef, SchemaRegistry, Submission, ValidateError, Value,
};

fn field(name: &str, ty: FieldType, required: bool) -> FieldSpec {
    FieldSpec {
        name: name.to_owned(),
        ty,
        required,
    }
}

fn post_schema(version: u32) -> SchemaDef {
    SchemaDef {
        type_name: "note.post".to_owned(),
        version,
        fields: vec![
            field("title", FieldType::Text, true),
            field("likes", FieldType::Int, false),
            field("pinned", FieldType::Bool, false),
            field("author_key", FieldType::Key, false),
        ],
    }
}

#[test]
fn spec_table_schema_registration_bounds_idempotency_and_conflicts() {
    assert_eq!(MAX_SCHEMA_FIELDS, 64);
    assert_eq!(MAX_NAME_BYTES, 128);

    let mut reg = SchemaRegistry::new();
    let long_name = "x".repeat(MAX_NAME_BYTES + 1);
    let too_many_fields: Vec<FieldSpec> = (0..=MAX_SCHEMA_FIELDS)
        .map(|i| field(&format!("f{i}"), FieldType::Bool, false))
        .collect();

    let malformed_cases = [
        (
            "empty_type_name",
            SchemaDef {
                type_name: String::new(),
                version: 1,
                fields: vec![field("a", FieldType::Bool, true)],
            },
        ),
        (
            "overlong_type_name",
            SchemaDef {
                type_name: long_name.clone(),
                version: 1,
                fields: vec![field("a", FieldType::Bool, true)],
            },
        ),
        (
            "zero_version",
            SchemaDef {
                type_name: "note.post".to_owned(),
                version: 0,
                fields: vec![field("a", FieldType::Bool, true)],
            },
        ),
        (
            "empty_fields",
            SchemaDef {
                type_name: "note.post".to_owned(),
                version: 1,
                fields: Vec::new(),
            },
        ),
        (
            "too_many_fields",
            SchemaDef {
                type_name: "note.post".to_owned(),
                version: 1,
                fields: too_many_fields,
            },
        ),
        (
            "duplicate_field_name",
            SchemaDef {
                type_name: "note.post".to_owned(),
                version: 1,
                fields: vec![
                    field("dup", FieldType::Text, true),
                    field("dup", FieldType::Int, false),
                ],
            },
        ),
    ];

    for (name, def) in malformed_cases {
        assert!(
            matches!(reg.register(def), Err(RegisterError::Malformed(_))),
            "case {name}"
        );
    }

    let v1 = post_schema(1);
    reg.register(v1.clone()).unwrap();
    reg.register(v1.clone()).unwrap();
    assert_eq!(reg.get("note.post", 1), Some(&v1));
    assert_eq!(reg.latest_version("note.post"), Some(1));

    let v1_conflict = SchemaDef {
        type_name: "note.post".to_owned(),
        version: 1,
        fields: vec![field("title", FieldType::Int, true)],
    };
    assert_eq!(
        reg.register(v1_conflict),
        Err(RegisterError::VersionConflict {
            type_name: "note.post".to_owned(),
            version: 1,
        })
    );

    reg.register(post_schema(2)).unwrap();
    assert_eq!(reg.latest_version("note.post"), Some(2));
    assert_eq!(reg.versions("note.post").count(), 2);
}

#[test]
fn spec_table_submission_validation_matrix() {
    let mut reg = SchemaRegistry::new();
    reg.register(post_schema(1)).unwrap();

    let ok_sub = Submission {
        type_name: "note.post".to_owned(),
        version: 1,
        fields: BTreeMap::from([
            ("title".to_owned(), Value::Text("hello".to_owned())),
            ("likes".to_owned(), Value::Int(5)),
            ("pinned".to_owned(), Value::Bool(true)),
            ("author_key".to_owned(), Value::Key([0xAB; 32])),
        ]),
    };
    assert_eq!(reg.validate(&ok_sub), Ok(()));

    let err_cases = [
        (
            "unknown_type",
            Submission {
                type_name: "note.missing".to_owned(),
                version: 1,
                fields: BTreeMap::new(),
            },
            ValidateError::UnknownType("note.missing".to_owned()),
        ),
        (
            "unknown_version",
            Submission {
                type_name: "note.post".to_owned(),
                version: 9,
                fields: BTreeMap::new(),
            },
            ValidateError::UnknownVersion {
                type_name: "note.post".to_owned(),
                version: 9,
            },
        ),
        (
            "unknown_field",
            Submission {
                type_name: "note.post".to_owned(),
                version: 1,
                fields: BTreeMap::from([
                    ("title".to_owned(), Value::Text("hi".to_owned())),
                    ("extra".to_owned(), Value::Bool(false)),
                ]),
            },
            ValidateError::UnknownField("extra".to_owned()),
        ),
        (
            "type_mismatch",
            Submission {
                type_name: "note.post".to_owned(),
                version: 1,
                fields: BTreeMap::from([("title".to_owned(), Value::Int(42))]),
            },
            ValidateError::TypeMismatch {
                field: "title".to_owned(),
                want: FieldType::Text,
                got: FieldType::Int,
            },
        ),
        (
            "missing_required",
            Submission {
                type_name: "note.post".to_owned(),
                version: 1,
                fields: BTreeMap::from([("likes".to_owned(), Value::Int(1))]),
            },
            ValidateError::MissingRequired("title".to_owned()),
        ),
    ];

    for (name, sub, expected) in err_cases {
        assert_eq!(reg.validate(&sub), Err(expected), "case {name}");
    }
}

#[test]
fn spec_table_admission_ledger_epochs_and_idempotency() {
    let mut ledger = AdmissionLedger::new();
    assert_eq!(ledger.epoch(), 0);
    assert_eq!(ledger.admitted_count(), 0);

    assert!(!ledger.advance_epoch(0));
    assert!(ledger.advance_epoch(2));
    assert_eq!(ledger.epoch(), 2);
    assert!(!ledger.advance_epoch(1));
    assert!(!ledger.advance_epoch(2));

    assert_eq!(ledger.admit("k1", 100, 1), AdmitOutcome::StaleEpoch);
    assert_eq!(ledger.admit("k1", 100, 2), AdmitOutcome::Admitted(0));
    assert_eq!(ledger.admit("k1", 100, 2), AdmitOutcome::Duplicate(0));
    assert_eq!(ledger.admit("k1", 999, 2), AdmitOutcome::Conflict);
    assert_eq!(ledger.admit("k2", 200, 3), AdmitOutcome::Admitted(1));
    assert_eq!(ledger.admitted_count(), 2);
}
