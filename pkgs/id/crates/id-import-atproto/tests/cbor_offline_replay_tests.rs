//! Defensive offline-replay verification tests for `id-import-atproto::cbor`
//! (`Refs #13787`).
//!
//! Covers trailing-byte rejection, shortest-form integer enforcement across
//! all CBOR widths, `i64` boundary roundtrips and out-of-range rejection,
//! canonical length-first map key ordering and duplicate/non-text key
//! rejection, invalid UTF-8 and unsupported CBOR tag/float/tag-42 framing
//! rejection, exact nesting-depth cap enforcement and forged huge-length
//! header resilience, and CIDv1 `dag-cbor`/`raw` link roundtrips.

use id_import_atproto::cbor::Value;
use id_import_atproto::cid::{Cid, DAG_CBOR_CODEC, RAW_CODEC};
use id_import_atproto::error::Error;

type TestResult = Result<(), String>;

#[test]
fn offline_replay_rejects_trailing_bytes_and_reports_streaming_offset() -> TestResult {
    let value = Value::Map(vec![
        ("rev".to_owned(), Value::Text("3k2yihcrp6f2c".to_owned())),
        ("version".to_owned(), Value::Int(3)),
    ]);
    let canonical = value
        .encode_canonical()
        .map_err(|err| format!("canonical encode failed: {err}"))?;

    let mut with_trailing = canonical.clone();
    with_trailing.push(0x00);

    match Value::decode_exact(&with_trailing) {
        Err(err) => {
            assert!(matches!(err, Error::NonCanonical(_)));
            assert_eq!(err.code(), "non_canonical");
            assert!(err.is_integrity_failure());
        }
        Ok(other) => {
            return Err(format!("expected trailing bytes rejection, got {other:?}"));
        }
    }

    let (decoded, used) = Value::decode(&with_trailing)
        .map_err(|err| format!("streaming decode failed: {err}"))?;
    assert_eq!(used, canonical.len());
    assert_eq!(
        decoded
            .encode_canonical()
            .map_err(|err| format!("re-encode failed: {err}"))?,
        canonical
    );
    Ok(())
}

#[test]
fn offline_replay_enforces_shortest_form_integers_and_i64_bounds() -> TestResult {
    let non_minimal_cases: &[&[u8]] = &[
        // 23 encoded in 1-byte form instead of inline
        &[0x18, 0x17],
        // 255 encoded in 2-byte form instead of 1-byte
        &[0x19, 0x00, 0xff],
        // 65_535 encoded in 4-byte form instead of 2-byte
        &[0x1a, 0x00, 0x00, 0xff, 0xff],
        // 4_294_967_295 encoded in 8-byte form instead of 4-byte
        &[0x1b, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff],
        // Indefinite-length byte string, text string, array, map
        &[0x5f, 0xff],
        &[0x7f, 0xff],
        &[0x9f, 0xff],
        &[0xbf, 0xff],
        // Reserved additional info values (28, 29, 30)
        &[0x1c],
        &[0x1d],
        &[0x1e],
    ];
    for bytes in non_minimal_cases {
        let err = Value::decode_exact(bytes);
        assert!(
            matches!(err, Err(Error::Cbor { .. })),
            "expected Cbor error for {bytes:02x?}, got {err:?}"
        );
    }

    // Out-of-range positive integer (i64::MAX + 1 = 0x8000_0000_0000_0000)
    // and out-of-range negative integer (arg = i64::MAX + 1 -> i64::MIN - 1).
    let pos_overflow = [0x1b, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00];
    let neg_overflow = [0x3b, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00];
    assert!(matches!(
        Value::decode_exact(&pos_overflow),
        Err(Error::Cbor { .. })
    ));
    assert!(matches!(
        Value::decode_exact(&neg_overflow),
        Err(Error::Cbor { .. })
    ));

    // Exact width boundaries and i64 extremes roundtrip byte-for-byte.
    let boundary_ints = [
        i64::MIN,
        -4_294_967_297,
        -4_294_967_296,
        -65_537,
        -65_536,
        -257,
        -256,
        -25,
        -24,
        -1,
        0,
        23,
        24,
        255,
        256,
        65_535,
        65_536,
        4_294_967_295,
        4_294_967_296,
        i64::MAX,
    ];
    for n in boundary_ints {
        let encoded = Value::Int(n)
            .encode_canonical()
            .map_err(|err| format!("encode {n} failed: {err}"))?;
        let decoded = Value::decode_exact(&encoded)
            .map_err(|err| format!("decode {n} failed: {err}"))?;
        assert_eq!(decoded, Value::Int(n));
        assert_eq!(
            decoded
                .encode_canonical()
                .map_err(|err| format!("re-encode {n} failed: {err}"))?,
            encoded
        );
    }
    Ok(())
}

#[test]
fn offline_replay_rejects_duplicate_unsorted_and_non_text_map_keys() -> TestResult {
    // Duplicate keys rejected by canonical encoder.
    let dup_map = Value::Map(vec![
        ("k".to_owned(), Value::Int(1)),
        ("k".to_owned(), Value::Int(2)),
    ]);
    assert!(matches!(
        dup_map.encode_canonical(),
        Err(Error::NonCanonical(_))
    ));

    // Duplicate keys rejected by strict decoder: {"a": 1, "a": 2}
    let dup_wire = [0xa2, 0x61, b'a', 0x01, 0x61, b'a', 0x02];
    assert!(matches!(
        Value::decode_exact(&dup_wire),
        Err(Error::Cbor { .. })
    ));

    // DAG-CBOR sorts map keys by encoded byte length first, then bytewise:
    // "b" (0x61 0x62) MUST precede "aa" (0x62 0x61 0x61).
    let lex_not_canonical = [0xa2, 0x62, b'a', b'a', 0x01, 0x61, b'b', 0x02];
    assert!(matches!(
        Value::decode_exact(&lex_not_canonical),
        Err(Error::Cbor { .. })
    ));

    let canonical_order = [0xa2, 0x61, b'b', 0x02, 0x62, b'a', b'a', 0x01];
    let decoded = Value::decode_exact(&canonical_order)
        .map_err(|err| format!("expected canonical length-first map to decode: {err}"))?;
    assert_eq!(
        decoded
            .encode_canonical()
            .map_err(|err| format!("re-encode failed: {err}"))?,
        canonical_order
    );

    // Non-text map key (integer 0) rejected by strict decoder: {0: 1}
    let int_key_wire = [0xa1, 0x00, 0x01];
    assert!(matches!(
        Value::decode_exact(&int_key_wire),
        Err(Error::Cbor { .. })
    ));
    Ok(())
}

#[test]
fn offline_replay_rejects_invalid_utf8_unsupported_tags_and_floats() -> TestResult {
    // Invalid UTF-8 in text string (major type 3, len 2, bytes 0xff 0xfe).
    assert!(matches!(
        Value::decode_exact(&[0x62, 0xff, 0xfe]),
        Err(Error::Cbor { .. })
    ));

    // Unsupported CBOR tags (tag 0, tag 41, tag 43).
    assert!(matches!(
        Value::decode_exact(&[0xc0, 0x60]),
        Err(Error::Cbor { .. })
    ));
    assert!(matches!(
        Value::decode_exact(&[0xd8, 0x29, 0x40]),
        Err(Error::Cbor { .. })
    ));
    assert!(matches!(
        Value::decode_exact(&[0xd8, 0x2b, 0x40]),
        Err(Error::Cbor { .. })
    ));

    // Tag 42 wrapping non-bytes (text string) fails closed.
    assert!(matches!(
        Value::decode_exact(&[0xd8, 0x2a, 0x61, b'a']),
        Err(Error::Cbor { .. })
    ));

    // Tag 42 missing leading 0x00 multibase identity prefix fails closed.
    let valid_cid = Cid::for_bytes(b"commit-block").to_bytes();
    let mut missing_prefix = vec![0xd8, 0x2a, 0x58];
    let cid_len = u8::try_from(valid_cid.len())
        .map_err(|err| format!("cid len overflow: {err}"))?;
    missing_prefix.push(cid_len);
    missing_prefix.extend_from_slice(&valid_cid);
    assert!(matches!(
        Value::decode_exact(&missing_prefix),
        Err(Error::Cbor { .. })
    ));

    // Tag 42 with 0x00 prefix but truncated CID bytes fails closed.
    assert!(matches!(
        Value::decode_exact(&[0xd8, 0x2a, 0x43, 0x00, 0x01, 0x71]),
        Err(Error::Cbor { .. })
    ));

    // Floats rejected in encoder, decoder (undefined + f64 1.0), and from_json.
    assert!(matches!(
        Value::Float(1.5).encode_canonical(),
        Err(Error::NonCanonical(_))
    ));
    assert!(matches!(
        Value::decode_exact(&[0xf7]),
        Err(Error::Cbor { .. })
    ));
    let f64_one = [0xfb, 0x3f, 0xf0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00];
    assert!(matches!(
        Value::decode_exact(&f64_one),
        Err(Error::Cbor { .. })
    ));
    assert!(matches!(
        Value::from_json(&serde_json::json!({"score": 0.25})),
        Err(Error::NonCanonical(_))
    ));
    assert!(matches!(
        Value::from_json(&serde_json::json!({"big": u64::MAX})),
        Err(Error::NonCanonical(_))
    ));
    Ok(())
}

#[test]
fn offline_replay_enforces_nesting_depth_cap_and_bounds_forged_lengths() -> TestResult {
    // 128 nested single-element arrays wrapping Null -> inner Null at depth 128 (accepted).
    let mut at_limit = vec![0x81; 128];
    at_limit.push(0xf6);
    assert!(Value::decode_exact(&at_limit).is_ok());

    // 129 nested single-element arrays wrapping Null -> inner Null at depth 129 (rejected).
    let mut over_limit = vec![0x81; 129];
    over_limit.push(0xf6);
    assert!(matches!(
        Value::decode_exact(&over_limit),
        Err(Error::Cbor { .. })
    ));

    // Forged length headers claiming u32::MAX elements/bytes fail cleanly without OOM.
    let forged_headers: &[&[u8]] = &[
        &[0x9a, 0xff, 0xff, 0xff, 0xff],
        &[0xba, 0xff, 0xff, 0xff, 0xff],
        &[0x5a, 0xff, 0xff, 0xff, 0xff],
        &[0x7a, 0xff, 0xff, 0xff, 0xff],
    ];
    for header in forged_headers {
        assert!(matches!(
            Value::decode_exact(header),
            Err(Error::Cbor { .. })
        ));
    }
    Ok(())
}

#[test]
fn offline_replay_cid_links_and_plc_text_prev_preserve_codec_and_type() -> TestResult {
    let dag_payload = b"signed-commit-bytes";
    let raw_payload = b"opaque-blob-bytes";
    let dag_cid = Cid::for_bytes(dag_payload);
    let raw_cid = Cid::for_blob_bytes(raw_payload);
    assert_eq!(dag_cid.codec(), DAG_CBOR_CODEC);
    assert_eq!(raw_cid.codec(), RAW_CODEC);
    assert!(dag_cid.verify_bytes(dag_payload));
    assert!(raw_cid.verify_bytes(raw_payload));

    let envelope = Value::Map(vec![
        ("blob".to_owned(), Value::Link(raw_cid)),
        ("commit".to_owned(), Value::Link(dag_cid)),
    ]);
    let bytes = envelope
        .encode_canonical()
        .map_err(|err| format!("encode failed: {err}"))?;
    let decoded = Value::decode_exact(&bytes)
        .map_err(|err| format!("decode failed: {err}"))?;

    let decoded_commit = decoded
        .get("commit")
        .ok_or_else(|| "missing commit link".to_owned())?
        .as_link()
        .map_err(|err| format!("commit not link: {err}"))?;
    let decoded_blob = decoded
        .get("blob")
        .ok_or_else(|| "missing blob link".to_owned())?
        .as_link()
        .map_err(|err| format!("blob not link: {err}"))?;
    assert_eq!(decoded_commit, dag_cid);
    assert_eq!(decoded_blob, raw_cid);

    // PLC JSON conversion keeps `prev` as Value::Text (not Value::Link).
    let plc_json = serde_json::json!({
        "prev": dag_cid.to_string(),
        "type": "plc_operation",
    });
    let plc_val = Value::from_json(&plc_json)
        .map_err(|err| format!("from_json failed: {err}"))?;
    let prev_field = plc_val
        .get("prev")
        .ok_or_else(|| "missing prev field".to_owned())?;
    assert!(matches!(prev_field.as_link(), Err(Error::NonCanonical(_))));
    assert_eq!(
        prev_field
            .as_text()
            .map_err(|err| format!("prev not text: {err}"))?,
        dag_cid.to_string()
    );
    Ok(())
}
