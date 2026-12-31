//! Additive integration tests for `id_core::canonical_cbor` (`#10181`, `#21556`):
//! deterministic encoding, strict profile rejection, and `RecordSpec` critical-field validation.

use id_core::canonical_cbor::{
    CborError, RecordSpec, Value, decode_canonical, encode_canonical, validate_record,
};

#[test]
fn canonical_roundtrip_sorts_map_keys_and_preserves_closed_value_model() -> Result<(), CborError> {
    let input = Value::Map(vec![
        (Value::Text("zeta".to_owned()), Value::Bool(true)),
        (Value::Text("a".to_owned()), Value::UInt(42)),
        (Value::Text("neg".to_owned()), Value::Int(-1_000)),
        (
            Value::Text("bin".to_owned()),
            Value::Bytes(vec![0xde, 0xad, 0xbe, 0xef]),
        ),
        (
            Value::Text("arr".to_owned()),
            Value::Array(vec![
                Value::Null,
                Value::Bool(false),
                Value::Text("roc".to_owned()),
            ]),
        ),
    ]);

    let encoded = encode_canonical(&input)?;
    let decoded = decode_canonical(&encoded)?;

    // Re-encoding the decoded value must produce identical canonical bytes.
    let reencoded = encode_canonical(&decoded)?;
    assert_eq!(encoded, reencoded);

    // Value accessors must match the decoded fields.
    assert_eq!(decoded.get_text("a").and_then(Value::as_u64), Some(42));
    assert_eq!(
        decoded.get_text("neg").and_then(Value::as_i64),
        Some(-1_000)
    );
    assert_eq!(
        decoded.get_text("zeta").and_then(Value::as_bool),
        Some(true)
    );
    assert_eq!(
        decoded.get_text("bin").and_then(Value::as_bytes),
        Some([0xde, 0xad, 0xbe, 0xef].as_slice())
    );
    let arr = decoded.get_text("arr").and_then(Value::as_array);
    assert_eq!(arr.map(<[Value]>::len), Some(3));
    Ok(())
}

#[test]
fn decoder_rejects_non_shortest_indefinite_float_and_trailing_bytes() -> Result<(), CborError> {
    // Empty input -> UnexpectedEof.
    assert_eq!(decode_canonical(&[]), Err(CborError::UnexpectedEof));

    // Non-shortest integer: 0x18 0x05 encodes 5 in 2 bytes instead of 0x05.
    assert_eq!(
        decode_canonical(&[0x18, 0x05]),
        Err(CborError::NonShortestForm)
    );

    // Indefinite-length array (0x9f ... 0xff) is forbidden.
    assert_eq!(
        decode_canonical(&[0x9f, 0xff]),
        Err(CborError::IndefiniteLength)
    );

    // IEEE 754 half-precision float (0xf9 0x00 0x00) is outside the closed model.
    assert_eq!(
        decode_canonical(&[0xf9, 0x00, 0x00]),
        Err(CborError::UnsupportedType { byte: 0xf9 })
    );

    // Trailing byte after a valid canonical integer (0x01 followed by 0x00).
    assert_eq!(
        decode_canonical(&[0x01, 0x00]),
        Err(CborError::TrailingBytes)
    );
    Ok(())
}

#[test]
fn validate_record_enforces_critical_fields_and_tolerates_unknown_optional_fields()
-> Result<(), CborError> {
    let spec = RecordSpec {
        known_fields: &["version", "kind"],
        critical_fields: &["version", "strict_ext"],
    };
    assert!(spec.is_known("version"));
    assert!(!spec.is_known("strict_ext"));
    assert!(spec.is_critical("strict_ext"));

    // Known fields + unknown non-critical field are tolerated.
    let ok_record = Value::Map(vec![
        (Value::Text("version".to_owned()), Value::UInt(1)),
        (
            Value::Text("kind".to_owned()),
            Value::Text("grant".to_owned()),
        ),
        (Value::Text("future_hint".to_owned()), Value::Bool(true)),
    ]);
    validate_record(&ok_record, &spec)?;

    // Unknown critical field must be rejected.
    let bad_critical = Value::Map(vec![
        (Value::Text("version".to_owned()), Value::UInt(1)),
        (Value::Text("strict_ext".to_owned()), Value::UInt(9)),
    ]);
    assert!(matches!(
        validate_record(&bad_critical, &spec),
        Err(CborError::UnknownCriticalField { .. })
    ));

    // Non-map value must fail validation.
    assert_eq!(
        validate_record(&Value::UInt(1), &spec),
        Err(CborError::InvalidMapKey)
    );
    Ok(())
}
