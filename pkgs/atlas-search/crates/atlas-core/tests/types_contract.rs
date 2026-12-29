#![allow(clippy::unwrap_used, clippy::expect_used)]

use atlas_core::types::{Row, Stmt, Value, parse_json_list, round6};

#[test]
fn types_value_row_stmt_and_helpers() {
    assert!(Value::Null.is_null());
    assert_eq!(Value::Integer(42).as_i64(), Some(42));
    assert_eq!(Value::Float(1.5).as_f64(), Some(1.5));
    assert_eq!(Value::text("hello").as_text(), Some("hello"));

    let row = Row::new(vec![
        ("id".to_owned(), Value::Integer(7)),
        ("score".to_owned(), Value::Float(0.75)),
        ("title".to_owned(), Value::text("doc")),
    ]);
    assert_eq!(row.get_i64("id"), Some(7));
    assert_eq!(row.get_f64("score"), Some(0.75));
    assert_eq!(row.get_text("title"), Some("doc"));
    assert!(row.get("missing").is_none());

    let stmt = Stmt::new("SELECT ?", vec![Value::Integer(1)]);
    assert_eq!(stmt.sql, "SELECT ?");
    assert_eq!(stmt.args.len(), 1);

    assert_eq!(parse_json_list(Some("[\"a\", \"b\"]")).len(), 2);
    assert!(parse_json_list(None).is_empty());
    assert!((round6(1.2345678) - 1.234568).abs() < 1e-9);
}
