#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::canonical_cbor::{CborError, RecordSpec, Value, validate_record};

#[test]
fn validate_record_enforces_critical_vs_non_critical_fields() {
    let spec = RecordSpec {
        known_fields: &["v", "body"],
        critical_fields: &["v", "body", "must_understand"],
    };

    let tolerated = Value::Map(vec![
        (Value::Text("v".to_owned()), Value::UInt(1)),
        (Value::Text("optional_ext".to_owned()), Value::Bool(true)),
    ]);
    assert!(validate_record(&tolerated, &spec).is_ok());

    let rejected = Value::Map(vec![
        (Value::Text("v".to_owned()), Value::UInt(1)),
        (Value::Text("must_understand".to_owned()), Value::UInt(9)),
    ]);
    assert_eq!(
        validate_record(&rejected, &spec),
        Err(CborError::UnknownCriticalField {
            field: "must_understand".to_owned(),
        })
    );
}
