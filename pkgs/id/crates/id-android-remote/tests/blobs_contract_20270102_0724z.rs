//! Contract tests for `id_android_remote::blobs` (Refs #32029).
//!
//! Exercises `blob_hash` determinism and 64-char lowercase hex formatting,
//! `blob_put_frame` boundary handling at 1 byte and `MAX_BLOB_BYTES`, empty
//! and oversize rejection, and `blob_receipt` schema validation without
//! unwrap/expect/panic.

use id_android_remote::blobs::{
    BlobReceipt, MAX_BLOB_BYTES, blob_hash, blob_put_frame, blob_receipt,
};
use serde_json::json;

#[test]
fn blob_hash_is_deterministic_lowercase_64_hex_and_sensitive_to_payload() {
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
fn blob_put_frame_accepts_one_byte_and_max_blob_bytes_and_encodes_base64() -> Result<(), String> {
    let small =
        blob_put_frame(b"A").map_err(|err| format!("1-byte blob_put_frame failed: {err}"))?;
    assert_eq!(small["type"], "blob_put");
    assert_eq!(small["hash"], blob_hash(b"A"));
    assert_eq!(small["data_base64"], "QQ==");

    let max_bytes = vec![0x5a_u8; MAX_BLOB_BYTES];
    let max_frame = blob_put_frame(&max_bytes)
        .map_err(|err| format!("MAX_BLOB_BYTES blob_put_frame failed: {err}"))?;
    assert_eq!(max_frame["type"], "blob_put");
    assert_eq!(max_frame["hash"], blob_hash(&max_bytes));
    assert!(max_frame["data_base64"].as_str().is_some());
    Ok(())
}

#[test]
fn blob_put_frame_rejects_empty_and_oversized_payloads() {
    assert!(blob_put_frame(b"").is_err());

    let oversize = vec![0x01_u8; MAX_BLOB_BYTES + 1];
    let res = blob_put_frame(&oversize);
    assert!(res.is_err());
    if let Err(err) = res {
        let msg = err.to_string();
        assert!(
            msg.contains(&(MAX_BLOB_BYTES + 1).to_string()),
            "unexpected error: {msg}"
        );
    }
}

#[test]
fn blob_receipt_validates_type_hash_and_unsigned_size() -> Result<(), String> {
    let hash = blob_hash(b"stored payload");
    let reply = json!({
        "type": "blob_stored",
        "hash": hash,
        "size": 14
    });
    let receipt = blob_receipt(&reply).map_err(|err| format!("blob_receipt failed: {err}"))?;
    assert_eq!(receipt, BlobReceipt { hash, size: 14 });

    assert!(blob_receipt(&json!({"type": "records", "hash": "ab", "size": 1})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "size": 1})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "hash": "ab"})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "hash": "ab", "size": -5})).is_err());
    Ok(())
}
