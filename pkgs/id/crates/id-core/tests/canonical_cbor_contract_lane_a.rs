//! Host integration tests for `id_core::canonical_cbor` covering deterministic
//! encoding, strict canonical decoding rejections, depth bounds, and record validation.

use id_core::canonical_cbor::{
    CborError, MAX_NESTING_DEPTH, RecordSpec, Value, decode_canonical, encode_canonical,
    validate_record,
};

#[test]
fn canonical_map_encoding_sorts_keys_by_encoded_bytes_and_round_trips() -> Result<(), String> {
    // CBOR canonical key order sorts by encoded key bytes:
    // shorter text strings sort before longer text strings ("z" < "aa").
    let unsorted = Value::Map(vec![
        (Value::Text(String::from("aa")), Value::UInt(2)),
        (Value::Text(String::from("z")), Value::UInt(1)),
        (Value::Text(String::from("b")), Value::Bool(true)),
    ]);

    let bytes = encode_canonical(&unsorted).map_err(|err| format!("encode failed: {err}"))?;
    let decoded = decode_canonical(&bytes).map_err(|err| format!("decode failed: {err}"))?;

    let expected = Value::Map(vec![
        (Value::Text(String::from("b")), Value::Bool(true)),
        (Value::Text(String::from("z")), Value::UInt(1)),
        (Value::Text(String::from("aa")), Value::UInt(2)),
    ]);
    assert_eq!(decoded, expected);

    // Re-encoding the decoded canonical value must produce identical bytes.
    let reencoded = encode_canonical(&decoded).map_err(|err| format!("reencode failed: {err}"))?;
    assert_eq!(reencoded, bytes);
    Ok(())
}

#[test]
fn decoder_rejects_non_canonical_indefinite_trailing_and_out_of_order_inputs() {
    // Empty input -> UnexpectedEof
    assert_eq!(decode_canonical(&[]), Err(CborError::UnexpectedEof));

    // Non-shortest integer (0x18 0x05 encodes 5 in 2 bytes instead of 0x05)
    assert_eq!(
        decode_canonical(&[0x18, 0x05]),
        Err(CborError::NonShortestForm)
    );

    // Indefinite-length array (0x9f ... 0xff)
    assert_eq!(
        decode_canonical(&[0x9f, 0xff]),
        Err(CborError::IndefiniteLength)
    );

    // Float / unsupported simple type (0xf9 = float16)
    assert_eq!(
        decode_canonical(&[0xf9, 0x00, 0x00]),
        Err(CborError::UnsupportedType { byte: 0xf9 })
    );

    // Trailing byte after valid integer 0
    assert_eq!(
        decode_canonical(&[0x00, 0x00]),
        Err(CborError::TrailingBytes)
    );

    // Out-of-order map keys: {"b": 1, "a": 2}
    assert_eq!(
        decode_canonical(&[0xa2, 0x61, b'b', 0x01, 0x61, b'a', 0x02]),
        Err(CborError::KeysOutOfOrder)
    );

    // Duplicate map keys: {"a": 1, "a": 2}
    assert_eq!(
        decode_canonical(&[0xa2, 0x61, b'a', 0x01, 0x61, b'a', 0x02]),
        Err(CborError::DuplicateKey)
    );
}

#[test]
fn nesting_depth_limit_is_enforced_on_both_encode_and_decode() -> Result<(), String> {
    let mut deep = Value::Null;
    for _ in 0..=MAX_NESTING_DEPTH {
        deep = Value::Array(vec![deep]);
    }
    assert_eq!(encode_canonical(&deep), Err(CborError::TooDeeplyNested));

    let mut raw = vec![0x81u8; (MAX_NESTING_DEPTH as usize) + 1];
    raw.push(0xf6);
    assert_eq!(decode_canonical(&raw), Err(CborError::TooDeeplyNested));

    // Exactly MAX_NESTING_DEPTH nested arrays must succeed.
    let mut at_limit = Value::Null;
    for _ in 0..MAX_NESTING_DEPTH {
        at_limit = Value::Array(vec![at_limit]);
    }
    let encoded =
        encode_canonical(&at_limit).map_err(|err| format!("at-limit encode failed: {err}"))?;
    let decoded =
        decode_canonical(&encoded).map_err(|err| format!("at-limit decode failed: {err}"))?;
    assert_eq!(decoded, at_limit);
    Ok(())
}

#[test]
fn validate_record_enforces_critical_fields_and_text_keys() {
    let spec = RecordSpec {
        known_fields: &["version", "body"],
        critical_fields: &["version", "sig_alg"],
    };

    // Known fields + unknown non-critical field -> Ok
    let ok_record = Value::Map(vec![
        (Value::Text(String::from("version")), Value::UInt(1)),
        (Value::Text(String::from("extra_hint")), Value::Bool(true)),
    ]);
    assert_eq!(validate_record(&ok_record, &spec), Ok(()));

    // Unknown critical field -> UnknownCriticalField
    let unknown_critical = Value::Map(vec![
        (Value::Text(String::from("version")), Value::UInt(1)),
        (
            Value::Text(String::from("sig_alg")),
            Value::Text(String::from("ed25519")),
        ),
    ]);
    assert_eq!(
        validate_record(&unknown_critical, &spec),
        Err(CborError::UnknownCriticalField {
            field: String::from("sig_alg"),
        })
    );

    // Non-text record key -> NonTextRecordKey
    let int_key = Value::Map(vec![(Value::UInt(1), Value::Null)]);
    assert_eq!(
        validate_record(&int_key, &spec),
        Err(CborError::NonTextRecordKey)
    );
}
