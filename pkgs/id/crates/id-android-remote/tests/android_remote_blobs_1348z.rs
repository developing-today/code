//! Integration tests for `id_android_remote::blobs` (#32029, #1831).

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use id_android_remote::blobs::{
    BlobReceipt, MAX_BLOB_BYTES, blob_hash, blob_put_frame, blob_receipt,
};
use serde_json::json;

#[test]
fn blob_hash_is_deterministic_64_lowercase_hex() {
    let first = blob_hash(b"hello android remote");
    let second = blob_hash(b"hello android remote");
    let other = blob_hash(b"hello android remote!");

    assert_eq!(first, second);
    assert_ne!(first, other);
    assert_eq!(first.len(), 64);
    assert!(
        first
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    );
}

#[test]
fn blob_put_frame_accepts_non_empty_up_to_max_and_encodes_base64() -> Result<(), String> {
    let payload = vec![0x5Au8; MAX_BLOB_BYTES];
    let frame = blob_put_frame(&payload).map_err(|err| err.to_string())?;

    assert_eq!(frame.get("type").and_then(|v| v.as_str()), Some("blob_put"));
    let encoded = frame
        .get("data_base64")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "missing base64 data_base64 field".to_owned())?;
    let decoded = STANDARD
        .decode(encoded)
        .map_err(|err| format!("invalid base64 body: {err}"))?;
    assert_eq!(decoded, payload);
    Ok(())
}

#[test]
fn blob_put_frame_rejects_empty_and_oversized_payloads() {
    assert!(blob_put_frame(&[]).is_err());

    let oversized = vec![0xA5u8; MAX_BLOB_BYTES + 1];
    assert!(blob_put_frame(&oversized).is_err());
}

#[test]
fn blob_receipt_parses_valid_blob_stored_frame() -> Result<(), String> {
    let expected_hash = blob_hash(b"stored payload");
    let frame = json!({
        "type": "blob_stored",
        "hash": expected_hash,
        "size": 14u64
    });

    let receipt = blob_receipt(&frame).map_err(|err| err.to_string())?;
    assert_eq!(
        receipt,
        BlobReceipt {
            hash: expected_hash,
            size: 14,
        }
    );
    Ok(())
}

#[test]
fn blob_receipt_rejects_wrong_type_or_missing_fields() {
    let wrong_type = json!({
        "type": "blob_put",
        "hash": blob_hash(b"abc"),
        "size": 3u64
    });
    assert!(blob_receipt(&wrong_type).is_err());

    let missing_hash = json!({
        "type": "blob_stored",
        "size": 3u64
    });
    assert!(blob_receipt(&missing_hash).is_err());

    let missing_size = json!({
        "type": "blob_stored",
        "hash": blob_hash(b"abc")
    });
    assert!(blob_receipt(&missing_size).is_err());

    let negative_size = json!({
        "type": "blob_stored",
        "hash": blob_hash(b"abc"),
        "size": -1
    });
    assert!(blob_receipt(&negative_size).is_err());
}
