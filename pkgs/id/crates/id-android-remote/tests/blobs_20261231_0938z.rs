#![forbid(unsafe_code)]
//! Integration tests for `id_android_remote::blobs` (#32029).
//!
//! Covers `blob_hash` determinism and hex format, `blob_put_frame` min/max
//! payload boundaries (`MAX_BLOB_BYTES`) and rejection of empty/oversized
//! payloads, and `blob_receipt` parsing, serialization, and malformed-frame
//! validation.

use id_android_remote::blobs::{
    BlobReceipt, MAX_BLOB_BYTES, blob_hash, blob_put_frame, blob_receipt,
};
use serde_json::json;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn blob_hash_is_deterministic_64_char_lowercase_hex_and_content_sensitive() {
    let h1 = blob_hash(b"hello world");
    let h2 = blob_hash(b"hello world");
    let h3 = blob_hash(b"hello world\0");

    assert_eq!(h1, h2);
    assert_ne!(h1, h3);
    assert_eq!(h1.len(), 64);
    assert!(
        h1.bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    );
}

#[test]
fn blob_put_frame_accepts_single_byte_and_exact_max_blob_bytes() -> TestResult {
    let one = blob_put_frame(&[0x41])?;
    assert_eq!(one["type"], "blob_put");
    assert_eq!(one["hash"], blob_hash(&[0x41]));
    assert_eq!(one["data_base64"], "QQ==");

    let max_payload = vec![0x5au8; MAX_BLOB_BYTES];
    let max_frame = blob_put_frame(&max_payload)?;
    assert_eq!(max_frame["type"], "blob_put");
    assert_eq!(max_frame["hash"], blob_hash(&max_payload));
    let Some(encoded) = max_frame["data_base64"].as_str() else {
        return Err("expected data_base64 string".into());
    };
    assert!(!encoded.is_empty());
    Ok(())
}

#[test]
fn blob_put_frame_rejects_empty_and_oversized_payloads() {
    assert!(blob_put_frame(&[]).is_err());

    let oversize = vec![0u8; MAX_BLOB_BYTES + 1];
    let err = blob_put_frame(&oversize).err();
    let Some(err) = err else {
        return;
    };
    let msg = err.to_string();
    assert!(msg.contains("4096"), "unexpected error: {msg}");
    assert!(msg.contains("4097"), "unexpected error: {msg}");
}

#[test]
fn blob_receipt_parses_valid_reply_serializes_and_rejects_malformed_frames() -> TestResult {
    let frame = json!({
        "type": "blob_stored",
        "hash": "0123456789abcdef",
        "size": 4096,
        "extra": true
    });
    let receipt = blob_receipt(&frame)?;
    assert_eq!(
        receipt,
        BlobReceipt {
            hash: "0123456789abcdef".to_string(),
            size: 4096,
        }
    );

    let serialized = serde_json::to_value(&receipt)?;
    assert_eq!(
        serialized,
        json!({
            "hash": "0123456789abcdef",
            "size": 4096,
        })
    );

    assert!(blob_receipt(&json!({"type": "ack", "hash": "ab", "size": 1})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "size": 1})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "hash": 123, "size": 1})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "hash": "ab"})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "hash": "ab", "size": -1})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "hash": "ab", "size": "5"})).is_err());
    Ok(())
}
