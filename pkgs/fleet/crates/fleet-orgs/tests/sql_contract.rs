#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_orgs::sql::Rows;
use serde_json::json;

#[test]
fn sql_rows_preserves_rows_and_cells() {
    let rows = Rows {
        rows: vec![
            vec![json!(1), json!("developing-today")],
            vec![json!(2), json!("fleet")],
        ],
    };
    assert_eq!(rows.rows.len(), 2);
    assert_eq!(rows.rows[0][1], json!("developing-today"));
    assert_eq!(rows.rows[1][0], json!(2));
}
