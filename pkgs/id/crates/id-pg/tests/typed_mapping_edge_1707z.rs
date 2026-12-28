//! Typed mapping, `int8` precision, JSON-shape enforcement, and mode/read-error
//! contract tests for `id-pg` (design #5805; Refs #5805, Refs #13761, Refs #13763).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_pg::{
    Audience, CollectionAllowlist, ColumnDecl, Consistency, DecodeError, Direction, ErrorCode,
    FieldShape, JsonShape, MAPPING_VERSION, MappedValue, ModeChoices, OrderKey, PageDecoder,
    PgType, ReadError, ReadMode, TYPE_JSONB, TYPE_NUMERIC, TypedDecoder, Value,
};

fn build_collection() -> CollectionAllowlist {
    CollectionAllowlist {
        schema: "public".to_owned(),
        relation: "ledger_entries".to_owned(),
        columns: vec![
            ColumnDecl {
                name: "id".to_owned(),
                filterable: true,
                orderable: true,
            },
            ColumnDecl {
                name: "amount".to_owned(),
                filterable: true,
                orderable: true,
            },
            ColumnDecl {
                name: "status".to_owned(),
                filterable: true,
                orderable: false,
            },
            ColumnDecl {
                name: "meta".to_owned(),
                filterable: false,
                orderable: false,
            },
            ColumnDecl {
                name: "raw_blob".to_owned(),
                filterable: false,
                orderable: false,
            },
        ],
        unique_key: vec!["id".to_owned()],
        max_limit: Some(100),
    }
}

fn build_decoder() -> TypedDecoder {
    let collection = build_collection();
    let mut types = BTreeMap::new();
    types.insert("id".to_owned(), PgType::Int8);
    types.insert("amount".to_owned(), PgType::Numeric);
    types.insert(
        "status".to_owned(),
        PgType::Enum {
            labels: vec!["open".to_owned(), "settled".to_owned()],
        },
    );
    types.insert(
        "meta".to_owned(),
        PgType::Jsonb {
            shape: Some(JsonShape::Record {
                fields: vec![
                    FieldShape {
                        name: "region".to_owned(),
                        shape: JsonShape::String,
                    },
                    FieldShape {
                        name: "retry".to_owned(),
                        shape: JsonShape::Nullable {
                            inner: Box::new(JsonShape::Integer),
                        },
                    },
                ],
            }),
        },
    );
    types.insert("raw_blob".to_owned(), PgType::Jsonb { shape: None });
    TypedDecoder::new(&collection, types).unwrap()
}

#[test]
fn typed_decoder_preserves_int8_extremes_numeric_text_and_json_shapes() {
    let decoder = build_decoder();
    assert_eq!(decoder.relation(), "ledger_entries");
    assert_eq!(decoder.mapping_version(), MAPPING_VERSION);

    // 9223372036854775807 (i64::MAX) cannot be represented accurately in f64.
    // On current main the decoder takes `numeric` only as a JSON number
    // (mapping.rs map_value), keeping its raw text exactly in the tagged
    // payload; a string-encoded numeric is a TypeMapping refusal.
    let body = br#"[
        {
            "id": 9223372036854775807,
            "amount": 12345678901234567890.0050,
            "status": "settled",
            "meta": {"region": "us-central", "retry": null},
            "raw_blob": {"opaque": [1, 2, 3]}
        }
    ]"#;

    let mut rows = decoder.decode(body).unwrap();
    assert_eq!(rows.len(), 1);
    let row = &mut rows[0];
    assert_eq!(row.len(), 5);
    assert_eq!(row.get("id"), Some(&MappedValue::Integer(i64::MAX)));
    assert_eq!(
        row.get("amount"),
        Some(&MappedValue::Tagged {
            type_id: TYPE_NUMERIC.to_owned(),
            payload: "12345678901234567890.0050".to_owned(),
        })
    );
    assert_eq!(
        row.get("status"),
        Some(&MappedValue::String("settled".to_owned()))
    );
    assert_eq!(
        row.get("meta"),
        Some(&MappedValue::Record(vec![
            (
                "region".to_owned(),
                MappedValue::String("us-central".to_owned()),
            ),
            ("retry".to_owned(), MappedValue::Null),
        ]))
    );
    assert_eq!(
        row.get("raw_blob"),
        Some(&MappedValue::Tagged {
            type_id: TYPE_JSONB.to_owned(),
            payload: r#"{"opaque":[1,2,3]}"#.to_owned(),
        })
    );

    // Keyset cursor extraction + cursor-only column stripping.
    let ordering = vec![OrderKey {
        column: "id".to_owned(),
        direction: Direction::Asc,
    }];
    let cursor = decoder.cursor(row, &ordering).unwrap();
    assert_eq!(cursor, vec![Value::Int(i64::MAX)]);

    decoder.drop_columns(row, &["id".to_owned()]);
    assert_eq!(row.get("id"), None);
    assert_eq!(row.len(), 4);
}

#[test]
fn type_mismatch_names_column_and_declared_type_without_leaking_value_and_undeclared_is_malformed()
{
    let decoder = build_decoder();

    // Undeclared enum label: error names column and "enum", never the secret value.
    let bad_enum = br#"[{"id": 1, "status": "secret_internal_state"}]"#;
    let err = decoder.decode(bad_enum).unwrap_err();
    assert_eq!(
        err,
        DecodeError::TypeMapping {
            column: "status".to_owned(),
            declared_type: "enum".to_owned(),
        }
    );

    // Undeclared extra field inside shaped jsonb record is refused.
    let bad_shape = br#"[{"id": 1, "meta": {"region": "eu", "retry": 2, "extra": "leak"}}]"#;
    assert_eq!(
        decoder.decode(bad_shape),
        Err(DecodeError::TypeMapping {
            column: "meta".to_owned(),
            declared_type: "jsonb".to_owned(),
        })
    );

    // Undeclared top-level column is refused as MalformedRow without naming the column.
    let extra_col = br#"[{"id": 1, "secret_password_hash": "xyz"}]"#;
    assert_eq!(decoder.decode(extra_col), Err(DecodeError::MalformedRow));

    // Non-JSON body returns NotJson.
    assert_eq!(
        decoder.decode(b"<html>502</html>"),
        Err(DecodeError::NotJson)
    );
}

#[test]
fn typed_decoder_constructor_rejects_missing_extra_or_invalid_type_declarations() {
    let collection = build_collection();

    // Missing declared column type.
    let mut incomplete = BTreeMap::new();
    incomplete.insert("id".to_owned(), PgType::Int8);
    assert!(TypedDecoder::new(&collection, incomplete).is_err());

    // Duplicate enum labels rejected at construction.
    let mut dup_enum = BTreeMap::new();
    dup_enum.insert("id".to_owned(), PgType::Int8);
    dup_enum.insert("amount".to_owned(), PgType::Numeric);
    dup_enum.insert(
        "status".to_owned(),
        PgType::Enum {
            labels: vec!["open".to_owned(), "open".to_owned()],
        },
    );
    dup_enum.insert("meta".to_owned(), PgType::Jsonb { shape: None });
    dup_enum.insert("raw_blob".to_owned(), PgType::Jsonb { shape: None });
    assert!(TypedDecoder::new(&collection, dup_enum).is_err());
}

#[test]
fn mode_choices_and_read_error_failure_bridge_enforce_explicit_mode_and_grantee_collapse() {
    let mut modes = ModeChoices::new();
    assert_eq!(
        modes.mode_for("ledger_entries"),
        Err(ReadError::ModeNotChosen)
    );

    modes.choose("ledger_entries", ReadMode::Live);
    assert_eq!(modes.mode_for("ledger_entries"), Ok(ReadMode::Live));
    assert_eq!(ReadMode::Live.name(), "live");
    assert_eq!(ReadMode::Materialized.name(), "materialized");
    assert_eq!(Consistency::PerRequest.name(), "per_request");

    // ModeNotChosen and WrongMode collapse to not_available for grantees.
    let not_chosen_failure = ReadError::ModeNotChosen.failure().unwrap();
    assert_eq!(
        not_chosen_failure.to_error(Audience::Grantee).code(),
        ErrorCode::NotAvailable
    );
    assert_eq!(
        ReadError::WrongMode {
            chosen: ReadMode::Materialized,
        }
        .code(),
        "not_available"
    );

    // SnapshotTooLarge has no source-failure form (owner-only code).
    assert_eq!(ReadError::SnapshotTooLarge.code(), "snapshot_too_large");
    assert_eq!(ReadError::SnapshotTooLarge.failure(), None);
}
