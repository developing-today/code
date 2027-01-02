//! Contract tests for `id_android_remote::blobs` (developing-today/code#32029).
//!
//! Verifies `blob_hash` determinism and hex format, `blob_put_frame` size
//! bounds and base64 encoding against the embedded shell contract, and
//! `parse_session_update` handling of `blob_stored` and `blob_put_failed`.

use anyhow::Result;
use base64::Engine as _;
use id_android_remote::blobs::{
    BlobReceipt, MAX_BLOB_BYTES, blob_hash, blob_put_frame, blob_receipt,
};
use id_android_remote::{
    RemoteInputRefusal, RemoteSessionUpdate, check_client_frame, parse_session_update,
};
use serde_json::json;

#[test]
fn blob_hash_is_deterministic_lowercase_64_hex_and_content_sensitive() {
    let h1 = blob_hash(b"hello world");
    let h2 = blob_hash(b"hello world");
    let h_other = blob_hash(b"hello world!");
    let h_empty = blob_hash(b"");

    assert_eq!(h1, h2);
    assert_ne!(h1, h_other);
    assert_ne!(h1, h_empty);
    assert_eq!(h1.len(), 64);
    assert!(
        h1.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    );
}

#[test]
fn blob_put_frame_enforces_size_bounds_and_roundtrips_base64_and_hash() -> Result<()> {
    let binary_payload: [u8; 6] = [0x00, 0x01, 0x7f, 0x80, 0xfe, 0xff];
    let frame = blob_put_frame(&binary_payload)?;
    assert_eq!(check_client_frame(&frame)?, "blob_put");
    assert_eq!(frame["type"], "blob_put");
    assert_eq!(frame["hash"], blob_hash(&binary_payload));

    let encoded = frame["data_base64"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("data_base64 must be a string"))?;
    let decoded = base64::engine::general_purpose::STANDARD.decode(encoded)?;
    assert_eq!(decoded.as_slice(), &binary_payload);

    let max_payload = vec![0xab_u8; MAX_BLOB_BYTES];
    let max_frame = blob_put_frame(&max_payload)?;
    assert_eq!(check_client_frame(&max_frame)?, "blob_put");
    assert_eq!(max_frame["hash"], blob_hash(&max_payload));

    assert!(blob_put_frame(b"").is_err());
    let oversize = vec![0xcd_u8; MAX_BLOB_BYTES + 1];
    assert!(blob_put_frame(&oversize).is_err());
    Ok(())
}

#[test]
fn blob_receipt_and_session_updates_handle_stored_and_refusals() -> Result<()> {
    let hash = blob_hash(b"pixel");
    let stored = json!({
        "type": "blob_stored",
        "hash": hash,
        "size": 5,
    });
    let receipt = blob_receipt(&stored)?;
    assert_eq!(
        receipt,
        BlobReceipt {
            hash: blob_hash(b"pixel"),
            size: 5,
        }
    );
    assert_eq!(
        parse_session_update(&stored)?,
        Some(RemoteSessionUpdate::BlobStored(receipt))
    );

    assert!(blob_receipt(&json!({"type": "view", "hash": "ab", "size": 1})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "size": 1})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "hash": "ab"})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "hash": "ab", "size": -1})).is_err());

    let clean_refusal = json!({
        "type": "error",
        "code": "blob_put_failed",
        "message": "quota exceeded",
    });
    assert_eq!(
        parse_session_update(&clean_refusal)?,
        Some(RemoteSessionUpdate::InputRefused(RemoteInputRefusal {
            event: "blob_put".to_owned(),
            reason: "quota exceeded".to_owned(),
        }))
    );

    let oversize_msg_refusal = json!({
        "type": "error",
        "code": "blob_put_failed",
        "message": "x".repeat(121),
    });
    assert_eq!(
        parse_session_update(&oversize_msg_refusal)?,
        Some(RemoteSessionUpdate::InputRefused(RemoteInputRefusal {
            event: "blob_put".to_owned(),
            reason: "blob_put_failed".to_owned(),
        }))
    );
    Ok(())
}
