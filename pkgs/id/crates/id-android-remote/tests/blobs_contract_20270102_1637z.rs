//! Contract tests for `id_android_remote::blobs` (#32029, #1831).
//!
//! Verifies Iroh content hashing, `blob_put` framing and byte-length
//! boundaries, `BlobReceipt` parsing and serialization, and
//! `parse_session_update` integration for `blob_stored` and
//! `blob_put_failed` frames.

use anyhow::{Result, anyhow};
use base64::Engine as _;
use id_android_remote::{
    RemoteInputRefusal, RemoteSessionUpdate,
    blobs::{BlobReceipt, MAX_BLOB_BYTES, blob_hash, blob_put_frame, blob_receipt},
    check_client_frame, parse_session_update,
};
use serde_json::json;

#[test]
fn blob_hash_is_64_char_lowercase_hex_and_matches_iroh_blobs() {
    let empty = blob_hash(b"");
    let hello = blob_hash(b"hello");
    let world = blob_hash(b"world");

    for digest in [&empty, &hello, &world] {
        assert_eq!(digest.len(), 64);
        assert!(
            digest
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        );
    }
    assert_eq!(hello, blob_hash(b"hello"));
    assert_ne!(empty, hello);
    assert_ne!(hello, world);
    assert_eq!(hello, iroh_blobs::Hash::new(b"hello").to_string());
}

#[test]
fn blob_put_frame_roundtrips_payload_at_min_and_max_boundaries() -> Result<()> {
    assert_eq!(MAX_BLOB_BYTES, 4096);

    let single = [0x00u8];
    let single_frame = blob_put_frame(&single)?;
    assert_eq!(single_frame["type"], "blob_put");
    assert_eq!(single_frame["hash"], blob_hash(&single));
    assert_eq!(check_client_frame(&single_frame)?, "blob_put");
    let single_b64 = single_frame["data_base64"]
        .as_str()
        .ok_or_else(|| anyhow!("missing data_base64"))?;
    assert_eq!(
        base64::engine::general_purpose::STANDARD.decode(single_b64)?,
        single
    );

    let max_payload: Vec<u8> = (0..MAX_BLOB_BYTES).map(|i| (i % 251) as u8).collect();
    let max_frame = blob_put_frame(&max_payload)?;
    assert_eq!(max_frame["type"], "blob_put");
    assert_eq!(max_frame["hash"], blob_hash(&max_payload));
    assert_eq!(check_client_frame(&max_frame)?, "blob_put");
    let max_b64 = max_frame["data_base64"]
        .as_str()
        .ok_or_else(|| anyhow!("missing data_base64"))?;
    assert_eq!(
        base64::engine::general_purpose::STANDARD.decode(max_b64)?,
        max_payload
    );
    Ok(())
}

#[test]
fn blob_put_frame_rejects_empty_and_oversize_payloads() -> Result<()> {
    let empty_err = match blob_put_frame(b"") {
        Ok(frame) => return Err(anyhow!("empty payload should fail, got {frame}")),
        Err(err) => err,
    };
    assert!(empty_err.to_string().contains("empty"));

    let oversize = vec![0xABu8; MAX_BLOB_BYTES + 1];
    let oversize_err = match blob_put_frame(&oversize) {
        Ok(frame) => return Err(anyhow!("oversize payload should fail, got {frame}")),
        Err(err) => err,
    };
    let msg = oversize_err.to_string();
    assert!(msg.contains("4096"));
    assert!(msg.contains("4097"));
    Ok(())
}

#[test]
fn blob_receipt_parses_valid_reply_and_rejects_malformed_frames() -> Result<()> {
    let hash = blob_hash(b"payload");
    let receipt = blob_receipt(&json!({
        "type": "blob_stored",
        "hash": hash,
        "size": 7,
    }))?;
    assert_eq!(
        receipt,
        BlobReceipt {
            hash: hash.clone(),
            size: 7,
        }
    );
    assert_eq!(
        serde_json::to_value(&receipt)?,
        json!({"hash": hash, "size": 7})
    );

    let malformed_cases = [
        json!({"type": "records", "hash": "ab", "size": 1}),
        json!({"hash": "ab", "size": 1}),
        json!({"type": "blob_stored", "size": 1}),
        json!({"type": "blob_stored", "hash": 123, "size": 1}),
        json!({"type": "blob_stored", "hash": "ab"}),
        json!({"type": "blob_stored", "hash": "ab", "size": -1}),
        json!({"type": "blob_stored", "hash": "ab", "size": "5"}),
    ];
    for frame in malformed_cases {
        assert!(blob_receipt(&frame).is_err());
    }
    Ok(())
}

#[test]
fn parse_session_update_maps_blob_stored_and_blob_put_failed() -> Result<()> {
    let hash = blob_hash(b"hello");
    let stored = json!({
        "type": "blob_stored",
        "hash": hash,
        "size": 5,
    });
    assert_eq!(
        parse_session_update(&stored)?,
        Some(RemoteSessionUpdate::BlobStored(BlobReceipt {
            hash,
            size: 5,
        }))
    );

    let refused_msg = json!({
        "type": "error",
        "code": "blob_put_failed",
        "message": "quota exceeded",
    });
    assert_eq!(
        parse_session_update(&refused_msg)?,
        Some(RemoteSessionUpdate::InputRefused(RemoteInputRefusal {
            event: "blob_put".to_owned(),
            reason: "quota exceeded".to_owned(),
        }))
    );

    let refused_ctrl = json!({
        "type": "error",
        "code": "blob_put_failed",
        "message": "bad\nreason",
    });
    assert_eq!(
        parse_session_update(&refused_ctrl)?,
        Some(RemoteSessionUpdate::InputRefused(RemoteInputRefusal {
            event: "blob_put".to_owned(),
            reason: "blob_put_failed".to_owned(),
        }))
    );

    let refused_blank = json!({
        "type": "error",
        "code": "blob_put_failed",
        "message": "   ",
    });
    assert_eq!(
        parse_session_update(&refused_blank)?,
        Some(RemoteSessionUpdate::InputRefused(RemoteInputRefusal {
            event: "blob_put".to_owned(),
            reason: "blob_put_failed".to_owned(),
        }))
    );
    Ok(())
}
