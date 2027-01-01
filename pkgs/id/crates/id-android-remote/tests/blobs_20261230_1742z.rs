//! Integration tests for `id_android_remote::blobs` covering `blob_hash`
//! determinism, `blob_put_frame` size boundaries and base64/hash contract,
//! and `blob_receipt` parsing & validation for the Android shell.
//!
//! Refs #32029.

use base64::Engine as _;
use id_android_remote::blobs::{
    BlobReceipt, MAX_BLOB_BYTES, blob_hash, blob_put_frame, blob_receipt,
};
use serde_json::json;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn blob_hash_is_deterministic_and_distinct() {
    let h1 = blob_hash(b"hello world");
    let h2 = blob_hash(b"hello world");
    let h3 = blob_hash(b"hello world!");
    assert_eq!(h1, h2);
    assert_ne!(h1, h3);
    assert!(!h1.is_empty());
    assert!(
        h1.chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    );
}

#[test]
fn blob_put_frame_accepts_min_and_max_payloads_with_matching_hash_and_base64() -> TestResult {
    let single = [0x42u8];
    let frame_min = blob_put_frame(&single)?;
    assert_eq!(
        frame_min.get("type").and_then(serde_json::Value::as_str),
        Some("blob_put")
    );
    assert_eq!(
        frame_min.get("hash").and_then(serde_json::Value::as_str),
        Some(blob_hash(&single).as_str())
    );
    let b64 = frame_min
        .get("data_base64")
        .and_then(serde_json::Value::as_str)
        .ok_or("missing data_base64")?;
    let decoded = base64::engine::general_purpose::STANDARD.decode(b64)?;
    assert_eq!(decoded, single);

    let max_payload = vec![0xab_u8; MAX_BLOB_BYTES];
    let frame_max = blob_put_frame(&max_payload)?;
    assert_eq!(
        frame_max.get("hash").and_then(serde_json::Value::as_str),
        Some(blob_hash(&max_payload).as_str())
    );
    Ok(())
}

#[test]
fn blob_put_frame_rejects_empty_and_oversize_payloads() {
    assert!(blob_put_frame(&[]).is_err());
    let over = vec![0u8; MAX_BLOB_BYTES + 1];
    assert!(blob_put_frame(&over).is_err());
}

#[test]
fn blob_receipt_parses_valid_reply_and_rejects_malformed_frames() -> TestResult {
    let valid = json!({
        "type": "blob_stored",
        "hash": "0123456789abcdef",
        "size": 128
    });
    let rcpt = blob_receipt(&valid)?;
    assert_eq!(
        rcpt,
        BlobReceipt {
            hash: "0123456789abcdef".to_owned(),
            size: 128,
        }
    );

    let serialized = serde_json::to_value(&rcpt)?;
    assert_eq!(
        serialized.get("hash").and_then(serde_json::Value::as_str),
        Some("0123456789abcdef")
    );
    assert_eq!(
        serialized.get("size").and_then(serde_json::Value::as_u64),
        Some(128)
    );

    // Wrong frame type.
    assert!(blob_receipt(&json!({"type": "blob_put", "hash": "abc", "size": 1})).is_err());
    // Missing hash.
    assert!(blob_receipt(&json!({"type": "blob_stored", "size": 1})).is_err());
    // Missing size.
    assert!(blob_receipt(&json!({"type": "blob_stored", "hash": "abc"})).is_err());
    // Negative size.
    assert!(blob_receipt(&json!({"type": "blob_stored", "hash": "abc", "size": -1})).is_err());
    Ok(())
}
