//! Contract tests for `id_android_remote::blobs` public constants, framing, and receipts.
//!
//! Refs #32029.

use id_android_remote::blobs::{
    BlobReceipt, MAX_BLOB_BYTES, blob_hash, blob_put_frame, blob_receipt,
};
use serde_json::json;

#[test]
fn max_blob_bytes_and_hash_format_are_stable() {
    assert_eq!(MAX_BLOB_BYTES, 4096);
    let hash = blob_hash(b"hello world");
    assert_eq!(hash.len(), 64);
    assert!(
        hash.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    );
    assert_eq!(hash, blob_hash(b"hello world"));
    assert_ne!(hash, blob_hash(b"hello world!"));
}

#[test]
fn blob_put_frame_enforces_size_bounds_and_base64() {
    assert!(blob_put_frame(b"").is_err());
    assert!(blob_put_frame(&vec![1_u8; MAX_BLOB_BYTES + 1]).is_err());

    let ok = blob_put_frame(b"id");
    assert!(ok.is_ok());
    if let Ok(frame) = ok {
        assert_eq!(frame.get("type").and_then(|v| v.as_str()), Some("blob_put"));
        assert_eq!(
            frame.get("hash").and_then(|v| v.as_str()),
            Some(blob_hash(b"id").as_str())
        );
        assert_eq!(
            frame.get("data_base64").and_then(|v| v.as_str()),
            Some("aWQ=")
        );
    }

    assert!(blob_put_frame(&vec![7_u8; MAX_BLOB_BYTES]).is_ok());
}

#[test]
fn blob_receipt_validates_type_and_required_fields() {
    let valid = json!({
        "type": "blob_stored",
        "hash": "0123456789abcdef",
        "size": 12
    });
    assert_eq!(
        blob_receipt(&valid).ok(),
        Some(BlobReceipt {
            hash: "0123456789abcdef".to_owned(),
            size: 12,
        })
    );

    assert!(blob_receipt(&json!({"type": "other", "hash": "ab", "size": 2})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "size": 2})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "hash": "ab"})).is_err());
}
