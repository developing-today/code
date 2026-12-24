#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_import_atproto::plc::{PlcLogEntry, PlcOperation, verify_log};
use serde_json::json;

#[test]
fn plc_verify_log_and_parsers_reject_malformed_inputs() {
    assert!(verify_log(&json!([])).is_err());
    assert!(verify_log(&json!({})).is_err());
    assert!(verify_log(&json!([{"bad": true}])).is_err());

    assert!(PlcOperation::from_json(&json!({})).is_err());
    assert!(PlcLogEntry::from_json(&json!({})).is_err());
}
