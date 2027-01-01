//! Integration contract tests for `id_android_remote::blobs` (#32029).
//!
//! Strictly additive verification covering `MAX_BLOB_BYTES` (4096) boundary
//! enforcement, `blob_hash` determinism and lowercase hex format, `blob_put_frame`
//! encoding/contract validation, and `blob_receipt` reply parsing.

use id_android_remote::blobs::{BlobReceipt, MAX_BLOB_BYTES, blob_hash, blob_put_frame, blob_receipt};
use serde_json::json;

#[test]
fn blob_hash_is_deterministic_64_char_lowercase_hex() {
    let h1 = blob_hash(b"android-world-blob");
    let h2 = blob_hash(b"android-world-blob");
    let h3 = blob_hash(b"android-world-blob!");

    assert_eq!(h1, h2);
    assert_ne!(h1, h3);
    assert_eq!(h1.len(), 64);
    assert!(
        h1.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    );
}

#[test]
fn blob_put_frame_enforces_empty_and_max_blob_bytes_bounds() {
    assert_eq!(MAX_BLOB_BYTES, 4096);
    assert!(blob_put_frame(b"").is_err());
    assert!(blob_put_frame(&vec![0x5a; MAX_BLOB_BYTES + 1]).is_err());

    let exact = blob_put_frame(&vec![0x5a; MAX_BLOB_BYTES]);
    assert!(exact.is_ok());

    let sample = blob_put_frame(b"hello");
    assert!(sample.is_ok());
    if let Ok(frame) = sample {
        assert_eq!(frame["type"], "blob_put");
        assert_eq!(frame["hash"], blob_hash(b"hello"));
        assert_eq!(frame["data_base64"], "aGVsbG8=");
    }
}

#[test]
fn blob_receipt_accepts_valid_reply_and_rejects_incomplete_or_wrong_type() {
    let hash = blob_hash(b"payload");
    let ok_frame = json!({
        "type": "blob_stored",
        "hash": hash,
        "size": 7,
    });
    let parsed = blob_receipt(&ok_frame);
    assert!(parsed.is_ok());
    if let Ok(receipt) = parsed {
        assert_eq!(
            receipt,
            BlobReceipt {
                hash,
                size: 7,
            }
        );
    }

    assert!(blob_receipt(&json!({"type": "records", "hash": "ab", "size": 1})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "size": 1})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "hash": "ab"})).is_err());
}
