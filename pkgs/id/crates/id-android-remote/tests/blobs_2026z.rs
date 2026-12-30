//! Integration tests for `id_android_remote::blobs`.
//!
//! Verifies Iroh content hash determinism, `blob_put_frame` boundary checks
//! (`1..=MAX_BLOB_BYTES`), `blob_receipt` decoding and serialization, and
//! `parse_session_update` handling of `blob_stored` and nonfatal `blob_put_failed`.

use id_android_remote::blobs::{
    BlobReceipt, MAX_BLOB_BYTES, blob_hash, blob_put_frame, blob_receipt,
};
use id_android_remote::{RemoteInputRefusal, RemoteSessionUpdate, parse_session_update};
use serde_json::json;

#[test]
fn blob_hash_is_deterministic_lowercase_hex_and_put_frame_respects_bounds() {
    let payload = b"android-blob-payload";
    let h1 = blob_hash(payload);
    let h2 = blob_hash(payload);
    assert_eq!(h1, h2);
    assert_eq!(h1.len(), 64);
    assert!(h1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
    assert_ne!(h1, blob_hash(b"different-payload"));

    let frame = blob_put_frame(payload);
    assert!(frame.is_ok());
    if let Ok(v) = frame {
        assert_eq!(v["type"], "blob_put");
        assert_eq!(v["hash"], h1);
        assert_eq!(v["data_base64"], "YW5kcm9pZC1ibG9iLXBheWxvYWQ=");
    }

    // Exact upper bound (MAX_BLOB_BYTES) succeeds; empty and MAX_BLOB_BYTES + 1 fail.
    assert!(blob_put_frame(&[0xAB; MAX_BLOB_BYTES]).is_ok());
    assert!(blob_put_frame(&[]).is_err());
    assert!(blob_put_frame(&[0xAB; MAX_BLOB_BYTES + 1]).is_err());
}

#[test]
fn blob_receipt_and_session_update_handle_stored_and_nonfatal_refusal() {
    let valid_hash = blob_hash(b"hello");
    let stored = json!({
        "type": "blob_stored",
        "hash": valid_hash,
        "size": 5
    });

    let receipt = blob_receipt(&stored);
    assert!(receipt.is_ok());
    if let Ok(r) = receipt {
        assert_eq!(
            r,
            BlobReceipt {
                hash: valid_hash.clone(),
                size: 5,
            }
        );
        let serialized = serde_json::to_value(&r);
        assert_eq!(
            serialized.ok(),
            Some(json!({ "hash": valid_hash, "size": 5 }))
        );
    }

    // Malformed receipts fail closed.
    assert!(blob_receipt(&json!({ "type": "view" })).is_err());
    assert!(blob_receipt(&json!({ "type": "blob_stored", "size": 5 })).is_err());
    assert!(blob_receipt(&json!({ "type": "blob_stored", "hash": "aa" })).is_err());

    // Nonfatal `blob_put_failed` error frame maps to `InputRefused` without dropping the session.
    let err_frame = json!({
        "type": "error",
        "code": "blob_put_failed",
        "message": "quota exceeded for world blobs"
    });
    let update = parse_session_update(&err_frame);
    assert_eq!(
        update.ok().flatten(),
        Some(RemoteSessionUpdate::InputRefused(RemoteInputRefusal {
            event: "blob_put".to_owned(),
            reason: "quota exceeded for world blobs".to_owned(),
        }))
    );
}
