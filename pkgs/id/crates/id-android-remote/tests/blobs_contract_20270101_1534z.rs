//! Integration contract tests for `id_android_remote::blobs` (Refs #1831, #32029).
//!
//! Locks `MAX_BLOB_BYTES`, `blob_hash`, `blob_put_frame` acceptance/rejection
//! boundaries, and `blob_receipt` parsing without modifying production code.

use id_android_remote::blobs::{
    BlobReceipt, MAX_BLOB_BYTES, blob_hash, blob_put_frame, blob_receipt,
};
use serde_json::json;

#[test]
fn max_blob_bytes_and_hash_format_match_contract() {
    assert_eq!(MAX_BLOB_BYTES, 4096);
    let h1 = blob_hash(b"hello");
    let h2 = blob_hash(b"hello");
    let h3 = blob_hash(b"world");
    assert_eq!(h1.len(), 64);
    assert!(
        h1.chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    );
    assert_eq!(h1, h2);
    assert_ne!(h1, h3);
}

#[test]
fn blob_put_frame_accepts_non_empty_up_to_limit_and_refuses_bounds() {
    let small = blob_put_frame(b"hello");
    assert!(small.is_ok());
    if let Ok(frame) = small {
        assert_eq!(frame["type"], "blob_put");
        assert_eq!(frame["hash"], blob_hash(b"hello"));
        assert_eq!(frame["data_base64"], "aGVsbG8=");
    }

    let exact_max = [42_u8; MAX_BLOB_BYTES];
    assert!(blob_put_frame(&exact_max).is_ok());

    assert!(blob_put_frame(b"").is_err());

    let over_max = [0_u8; MAX_BLOB_BYTES + 1];
    let err = blob_put_frame(&over_max);
    assert!(err.is_err());
    if let Err(msg) = err {
        assert!(msg.to_string().contains("4097"), "got: {msg}");
    }
}

#[test]
fn blob_receipt_parses_valid_reply_and_rejects_malformed_frames() {
    let valid = json!({
        "type": "blob_stored",
        "hash": "deadbeef",
        "size": 128
    });
    assert_eq!(
        blob_receipt(&valid).ok(),
        Some(BlobReceipt {
            hash: "deadbeef".to_owned(),
            size: 128,
        })
    );

    assert!(blob_receipt(&json!({"type": "records", "hash": "ab", "size": 2})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "size": 2})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "hash": "ab"})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "hash": "ab", "size": "2"})).is_err());
}
