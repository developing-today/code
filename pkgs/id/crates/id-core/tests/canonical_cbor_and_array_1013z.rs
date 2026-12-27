#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::{
    CborError, MAX_NESTING_DEPTH, RecordSpec, Value, decode_canonical, encode_canonical,
    validate_record,
};

#[test]
fn canonical_cbor_round_trips_and_sorts_map_keys_deterministically() {
    let v1 = Value::Map(vec![
        (Value::Text("zz".to_owned()), Value::UInt(2)),
        (Value::Text("a".to_owned()), Value::Int(-42)),
        (
            Value::Text("nested".to_owned()),
            Value::Array(vec![
                Value::Null,
                Value::Bool(true),
                Value::Bytes(vec![0xde, 0xad, 0xbe, 0xef]),
            ]),
        ),
    ]);
    let v2 = Value::Map(vec![
        (Value::Text("a".to_owned()), Value::Int(-42)),
        (
            Value::Text("nested".to_owned()),
            Value::Array(vec![
                Value::Null,
                Value::Bool(true),
                Value::Bytes(vec![0xde, 0xad, 0xbe, 0xef]),
            ]),
        ),
        (Value::Text("zz".to_owned()), Value::UInt(2)),
    ]);

    let enc1 = encode_canonical(&v1).unwrap();
    let enc2 = encode_canonical(&v2).unwrap();
    assert_eq!(enc1, enc2);

    let decoded = decode_canonical(&enc1).unwrap();
    assert_eq!(decoded.get_text("a").and_then(Value::as_i64), Some(-42));
    assert_eq!(decoded.get_text("zz").and_then(Value::as_u64), Some(2));
}

#[test]
fn canonical_cbor_decoder_rejects_non_canonical_encodings_and_deep_nesting() {
    assert_eq!(decode_canonical(&[]), Err(CborError::UnexpectedEof));
    assert_eq!(CborError::UnexpectedEof.code(), "unexpected_eof");

    // Non-shortest integer: 5 encoded with 1-byte argument (0x18 0x05).
    assert_eq!(
        decode_canonical(&[0x18, 0x05]),
        Err(CborError::NonShortestForm)
    );
    // Indefinite-length array (0x9f 0xff).
    assert_eq!(
        decode_canonical(&[0x9f, 0xff]),
        Err(CborError::IndefiniteLength)
    );
    // Trailing bytes after CBOR null (0xf6 0xf6).
    assert_eq!(
        decode_canonical(&[0xf6, 0xf6]),
        Err(CborError::TrailingBytes)
    );
    // Half-precision float (0xf9 0x00 0x00) is outside closed value model.
    assert_eq!(
        decode_canonical(&[0xf9, 0x00, 0x00]),
        Err(CborError::UnsupportedType { byte: 0xf9 })
    );

    // Nesting beyond MAX_NESTING_DEPTH must fail cleanly.
    let mut deep = Value::Null;
    for _ in 0..=MAX_NESTING_DEPTH {
        deep = Value::Array(vec![deep]);
    }
    assert_eq!(encode_canonical(&deep), Err(CborError::TooDeeplyNested));
}

#[test]
fn validate_record_enforces_critical_fields_and_text_keys() {
    let spec = RecordSpec {
        known_fields: &["version", "kind"],
        critical_fields: &["version", "must_understand"],
    };
    assert!(spec.is_known("version"));
    assert!(spec.is_critical("must_understand"));

    // Known + unknown non-critical field passes.
    let ok_rec = Value::Map(vec![
        (Value::Text("version".to_owned()), Value::UInt(1)),
        (Value::Text("future_ext".to_owned()), Value::Bool(true)),
    ]);
    assert_eq!(validate_record(&ok_rec, &spec), Ok(()));

    // Unknown critical field rejects.
    let bad_crit = Value::Map(vec![
        (Value::Text("version".to_owned()), Value::UInt(1)),
        (Value::Text("must_understand".to_owned()), Value::UInt(9)),
    ]);
    assert_eq!(
        validate_record(&bad_crit, &spec),
        Err(CborError::UnknownCriticalField {
            field: "must_understand".to_owned(),
        })
    );

    // Non-text key in record map rejects.
    let bad_key = Value::Map(vec![(Value::UInt(1), Value::Text("v".to_owned()))]);
    assert_eq!(
        validate_record(&bad_key, &spec),
        Err(CborError::NonTextRecordKey)
    );
}
