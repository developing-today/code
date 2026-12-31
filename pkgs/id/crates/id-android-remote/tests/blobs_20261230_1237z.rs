//! Integration tests for `id_android_remote::blobs` (Refs #32029).

use base64::Engine as _;
use id_android_remote::blobs::{
    BlobReceipt, MAX_BLOB_BYTES, blob_hash, blob_put_frame, blob_receipt,
};
use id_android_remote::check_client_frame;
use serde_json::json;

#[test]
fn blob_put_frame_accepts_min_and_exact_max_boundaries_and_matches_contract() {
    let small = b"x";
    let small_frame = blob_put_frame(small);
    assert!(small_frame.is_ok());
    if let Ok(frame) = small_frame {
        assert_eq!(frame["type"], "blob_put");
        assert_eq!(frame["hash"], blob_hash(small));
        assert_eq!(
            frame["data_base64"],
            base64::engine::general_purpose::STANDARD.encode(small)
        );
        assert_eq!(check_client_frame(&frame).ok().as_deref(), Some("blob_put"));
    }

    let max_payload = vec![0x5a_u8; MAX_BLOB_BYTES];
    let max_frame = blob_put_frame(&max_payload);
    assert!(max_frame.is_ok());
    if let Ok(frame) = max_frame {
        assert_eq!(frame["hash"], blob_hash(&max_payload));
        assert_eq!(check_client_frame(&frame).ok().as_deref(), Some("blob_put"));
    }
}

#[test]
fn blob_put_frame_rejects_empty_and_oversize_payloads() {
    assert!(blob_put_frame(&[]).is_err());

    let too_large = vec![0xab_u8; MAX_BLOB_BYTES + 1];
    assert!(blob_put_frame(&too_large).is_err());
}

#[test]
fn blob_hash_is_lowercase_64_hex_and_content_addressed() {
    let h1 = blob_hash(b"alpha");
    let h2 = blob_hash(b"alpha");
    let h3 = blob_hash(b"beta");

    assert_eq!(h1, h2);
    assert_ne!(h1, h3);
    assert_eq!(h1.len(), 64);
    assert!(
        h1.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    );
}

#[test]
fn blob_receipt_parses_valid_reply_and_rejects_malformed_frames() {
    let hash = blob_hash(b"hello world");
    let reply = json!({
        "type": "blob_stored",
        "hash": hash,
        "size": 11,
    });
    assert_eq!(
        blob_receipt(&reply).ok(),
        Some(BlobReceipt { hash, size: 11 })
    );

    assert!(blob_receipt(&json!({"type": "view", "hash": "00", "size": 1})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "size": 1})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "hash": "00"})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "hash": "00", "size": -1})).is_err());
}
