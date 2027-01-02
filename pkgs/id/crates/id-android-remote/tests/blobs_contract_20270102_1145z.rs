//! Contract tests for `id_android_remote::blobs` upload frame and receipt parsing (Refs #32029).

use base64::Engine as _;
use id_android_remote::blobs::{
    BlobReceipt, MAX_BLOB_BYTES, blob_hash, blob_put_frame, blob_receipt,
};
use serde_json::json;

#[test]
fn blob_hash_is_deterministic_64_char_lowercase_hex() {
    let a = blob_hash(b"android-world-blob");
    let b = blob_hash(b"android-world-blob");
    let c = blob_hash(b"android-world-blob-2");
    assert_eq!(a, b);
    assert_ne!(a, c);
    assert_eq!(a.len(), 64);
    assert!(
        a.bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    );
}

#[test]
fn blob_put_frame_accepts_min_and_max_boundaries_and_matches_base64() -> anyhow::Result<()> {
    let single = blob_put_frame(&[0x42])?;
    assert_eq!(single["type"], "blob_put");
    assert_eq!(single["hash"], blob_hash(&[0x42]));
    assert_eq!(
        single["data_base64"],
        base64::engine::general_purpose::STANDARD.encode([0x42])
    );

    let max_payload = vec![0xAB; MAX_BLOB_BYTES];
    let max_frame = blob_put_frame(&max_payload)?;
    assert_eq!(max_frame["type"], "blob_put");
    assert_eq!(max_frame["hash"], blob_hash(&max_payload));
    assert_eq!(
        max_frame["data_base64"],
        base64::engine::general_purpose::STANDARD.encode(&max_payload)
    );
    Ok(())
}

#[test]
fn blob_put_frame_rejects_empty_and_oversized_payloads_before_send() {
    assert!(blob_put_frame(&[]).is_err());
    let oversize = vec![0xFF; MAX_BLOB_BYTES + 1];
    let err = blob_put_frame(&oversize);
    assert!(err.is_err());
    if let Err(error) = err {
        let msg = error.to_string();
        assert!(msg.contains("4096"), "expected max size in error: {msg}");
        assert!(msg.contains("4097"), "expected actual size in error: {msg}");
    }
}

#[test]
fn blob_receipt_parses_valid_frame_serializes_and_rejects_malformed_frames() -> anyhow::Result<()> {
    let hash = blob_hash(b"stored-blob");
    let frame = json!({
        "type": "blob_stored",
        "hash": hash,
        "size": 11,
        "extra_host_field": true,
    });
    let receipt = blob_receipt(&frame)?;
    assert_eq!(
        receipt,
        BlobReceipt {
            hash: hash.clone(),
            size: 11,
        }
    );
    let serialized = serde_json::to_value(&receipt)?;
    assert_eq!(serialized, json!({ "hash": hash, "size": 11 }));

    for invalid in [
        json!({ "type": "blob_put", "hash": "ab", "size": 2 }),
        json!({ "type": "blob_stored", "size": 2 }),
        json!({ "type": "blob_stored", "hash": "ab" }),
        json!({ "type": "blob_stored", "hash": 123, "size": 2 }),
        json!({ "type": "blob_stored", "hash": "ab", "size": -1 }),
        json!({ "type": "blob_stored", "hash": "ab", "size": "2" }),
    ] {
        assert!(
            blob_receipt(&invalid).is_err(),
            "expected error for invalid blob_stored frame: {invalid}"
        );
    }
    Ok(())
}
