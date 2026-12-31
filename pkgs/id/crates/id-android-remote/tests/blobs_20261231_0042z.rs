//! Integration tests for `id_android_remote::blobs` (Refs #32029).

use anyhow::Result;
use base64::Engine as _;
use id_android_remote::blobs::{
    BlobReceipt, MAX_BLOB_BYTES, blob_hash, blob_put_frame, blob_receipt,
};
use serde_json::json;

#[test]
fn blob_hash_is_deterministic_lowercase_hex_and_sensitive_to_content() {
    let h1 = blob_hash(b"hello world");
    let h2 = blob_hash(b"hello world");
    let h3 = blob_hash(b"hello world!");
    assert_eq!(h1, h2);
    assert_ne!(h1, h3);
    assert_eq!(h1.len(), 64);
    assert!(
        h1.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    );
}

#[test]
fn blob_put_frame_enforces_size_bounds_and_encodes_hash_and_base64() -> Result<()> {
    assert!(blob_put_frame(&[]).is_err());

    let one_byte = [0x42_u8];
    let frame = blob_put_frame(&one_byte)?;
    assert_eq!(
        frame,
        json!({
            "type": "blob_put",
            "hash": blob_hash(&one_byte),
            "data_base64": base64::engine::general_purpose::STANDARD.encode(one_byte),
        })
    );

    let max_payload = vec![0xab_u8; MAX_BLOB_BYTES];
    let max_frame = blob_put_frame(&max_payload)?;
    assert_eq!(max_frame["type"], "blob_put");
    assert_eq!(
        max_frame["hash"].as_str(),
        Some(blob_hash(&max_payload).as_str())
    );
    assert_eq!(
        max_frame["data_base64"].as_str(),
        Some(
            base64::engine::general_purpose::STANDARD
                .encode(&max_payload)
                .as_str()
        )
    );

    let too_large = vec![0xab_u8; MAX_BLOB_BYTES + 1];
    assert!(blob_put_frame(&too_large).is_err());
    Ok(())
}

#[test]
fn blob_receipt_parses_valid_reply_and_rejects_malformed_frames() -> Result<()> {
    let expected_hash = blob_hash(b"payload");
    let valid = json!({
        "type": "blob_stored",
        "hash": expected_hash,
        "size": 7_u64,
    });
    assert_eq!(
        blob_receipt(&valid)?,
        BlobReceipt {
            hash: expected_hash.clone(),
            size: 7,
        }
    );

    // Wrong frame type.
    assert!(
        blob_receipt(&json!({
            "type": "blob_put",
            "hash": expected_hash,
            "size": 7,
        }))
        .is_err()
    );
    // Missing hash.
    assert!(
        blob_receipt(&json!({
            "type": "blob_stored",
            "size": 7,
        }))
        .is_err()
    );
    // Missing or non-u64 size.
    assert!(
        blob_receipt(&json!({
            "type": "blob_stored",
            "hash": expected_hash,
        }))
        .is_err()
    );
    assert!(
        blob_receipt(&json!({
            "type": "blob_stored",
            "hash": expected_hash,
            "size": -1,
        }))
        .is_err()
    );
    Ok(())
}
