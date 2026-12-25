#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_pg::{
    MAPPING_VERSION, PgType, TYPE_DATE, TYPE_INTERVAL, TYPE_JSON, TYPE_JSONB, TYPE_NUMERIC,
    TYPE_TIME, TYPE_TIMETZ,
};

#[test]
fn mapping_version_and_type_constants_are_stable() {
    assert_eq!(MAPPING_VERSION, 1);
    assert!(!TYPE_NUMERIC.is_empty());
    assert!(!TYPE_DATE.is_empty());
    assert!(!TYPE_TIME.is_empty());
    assert!(!TYPE_TIMETZ.is_empty());
    assert!(!TYPE_INTERVAL.is_empty());
    assert!(!TYPE_JSON.is_empty());
    assert!(!TYPE_JSONB.is_empty());
}

#[test]
fn pg_type_names_cover_scalars_enums_and_arrays() {
    assert_eq!(PgType::Boolean.name(), "boolean");
    assert_eq!(PgType::Int2.name(), "int2");
    assert_eq!(PgType::Int4.name(), "int4");
    assert_eq!(PgType::Int8.name(), "int8");
    assert_eq!(PgType::Float4.name(), "float4");
    assert_eq!(PgType::Float8.name(), "float8");
    assert_eq!(PgType::Numeric.name(), "numeric");
    assert_eq!(PgType::Text.name(), "text");
    assert_eq!(PgType::Varchar.name(), "varchar");
    assert_eq!(PgType::Char.name(), "char");
    assert_eq!(PgType::Bytea.name(), "bytea");
    assert_eq!(PgType::Timestamptz.name(), "timestamptz");
    assert_eq!(PgType::Date.name(), "date");
    assert_eq!(PgType::Uuid.name(), "uuid");

    let enum_ty = PgType::Enum {
        labels: vec!["open".to_owned(), "closed".to_owned()],
    };
    assert!(!enum_ty.name().is_empty());

    let arr_ty = PgType::Array {
        element: Box::new(PgType::Int4),
    };
    assert!(!arr_ty.name().is_empty());
}
