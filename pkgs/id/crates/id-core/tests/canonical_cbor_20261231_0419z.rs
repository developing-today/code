//! Additive contract tests for `id_core::canonical_cbor` (Refs #10181).

use id_core::canonical_cbor::{
    CborError, RecordSpec, Value, decode_canonical, encode_canonical, validate_record,
};

#[test]
fn canonical_cbor_round_trips_all_value_kinds_and_sorts_map_keys() -> Result<(), CborError> {
    let val = Value::Map(vec![
        (Value::Text("zz".to_owned()), Value::Bool(true)),
        (Value::Text("a".to_owned()), Value::UInt(42)),
        (Value::Text("neg".to_owned()), Value::Int(-7)),
        (
            Value::Text("bin".to_owned()),
            Value::Bytes(vec![0xde, 0xad]),
        ),
        (Value::Text("nil".to_owned()), Value::Null),
        (
            Value::Text("arr".to_owned()),
            Value::Array(vec![Value::UInt(1), Value::Text("two".to_owned())]),
        ),
    ]);

    let bytes = encode_canonical(&val)?;
    let decoded = decode_canonical(&bytes)?;

    assert_eq!(decoded.get_text("a").and_then(Value::as_u64), Some(42));
    assert_eq!(decoded.get_text("neg").and_then(Value::as_i64), Some(-7));
    assert_eq!(decoded.get_text("zz").and_then(Value::as_bool), Some(true));
    assert_eq!(
        decoded.get_text("bin").and_then(Value::as_bytes),
        Some([0xde_u8, 0xad].as_slice())
    );
    assert!(decoded.get_text("nil").is_some_and(Value::is_null));
    assert_eq!(
        decoded
            .get_text("arr")
            .and_then(Value::as_array)
            .map(<[Value]>::len),
        Some(2)
    );
    assert_eq!(decoded.get_text("missing"), None);

    // Re-encoding decoded value is byte-identical.
    assert_eq!(encode_canonical(&decoded)?, bytes);
    Ok(())
}

#[test]
fn canonical_cbor_rejects_non_canonical_wire_forms_and_validates_records() {
    // Non-shortest integer (0x18 0x05 instead of 0x05).
    assert_eq!(
        decode_canonical(&[0x18, 0x05]),
        Err(CborError::NonShortestForm)
    );
    assert_eq!(CborError::NonShortestForm.code(), "non_shortest_form");

    // Indefinite-length array (0x9f 0xff).
    assert_eq!(
        decode_canonical(&[0x9f, 0xff]),
        Err(CborError::IndefiniteLength)
    );
    assert_eq!(CborError::IndefiniteLength.code(), "indefinite_length");

    // Float (0xf9 0x00 0x00) is unsupported in the closed profile.
    assert!(matches!(
        decode_canonical(&[0xf9, 0x00, 0x00]),
        Err(CborError::UnsupportedType { byte: 0xf9 })
    ));

    // Trailing bytes after a complete integer (0x01 0x02).
    assert_eq!(
        decode_canonical(&[0x01, 0x02]),
        Err(CborError::TrailingBytes)
    );
    assert_eq!(CborError::TrailingBytes.code(), "trailing_bytes");

    // Out-of-order map keys ({2: 0, 1: 0} => 0xa2 0x02 0x00 0x01 0x00).
    assert_eq!(
        decode_canonical(&[0xa2, 0x02, 0x00, 0x01, 0x00]),
        Err(CborError::KeysOutOfOrder)
    );

    // Duplicate map keys ({1: 0, 1: 0} => 0xa2 0x01 0x00 0x01 0x00).
    assert_eq!(
        decode_canonical(&[0xa2, 0x01, 0x00, 0x01, 0x00]),
        Err(CborError::DuplicateKey)
    );

    // validate_record: unknown non-critical allowed, unknown critical rejected, non-text key rejected.
    let spec = RecordSpec {
        known_fields: &["version", "body"],
        critical_fields: &["version", "policy"],
    };
    assert!(spec.is_known("version"));
    assert!(spec.is_critical("policy"));
    assert!(!spec.is_known("policy"));

    let ok_rec = Value::Map(vec![
        (Value::Text("version".to_owned()), Value::UInt(1)),
        (Value::Text("future_hint".to_owned()), Value::Bool(false)),
    ]);
    assert_eq!(validate_record(&ok_rec, &spec), Ok(()));

    let bad_crit = Value::Map(vec![
        (Value::Text("version".to_owned()), Value::UInt(1)),
        (
            Value::Text("policy".to_owned()),
            Value::Text("strict".to_owned()),
        ),
    ]);
    assert_eq!(
        validate_record(&bad_crit, &spec),
        Err(CborError::UnknownCriticalField {
            field: "policy".to_owned(),
        })
    );

    let int_key = Value::Map(vec![(Value::UInt(1), Value::Text("x".to_owned()))]);
    assert_eq!(
        validate_record(&int_key, &spec),
        Err(CborError::NonTextRecordKey)
    );
}
