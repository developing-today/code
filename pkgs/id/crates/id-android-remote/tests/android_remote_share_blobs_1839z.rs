//! Integration tests for `id_android_remote::share` and `id_android_remote::blobs`
//! (#32141, #32029, #1831).

use anyhow::{Result, ensure};
use id_android_remote::blobs::{
    BlobReceipt, MAX_BLOB_BYTES, blob_hash, blob_put_frame, blob_receipt,
};
use id_android_remote::share::{
    MAX_FRIEND_NAME_CHARS, MAX_SHARE_HOURS, ShareKind, SharedCapability, share_frame,
    shared_capability,
};
use serde_json::json;

#[test]
fn share_kind_codes_and_scopes_match_contract() {
    assert_eq!(ShareKind::from_code(0), Some(ShareKind::Watch));
    assert_eq!(ShareKind::from_code(1), Some(ShareKind::Play));
    assert_eq!(ShareKind::from_code(2), Some(ShareKind::PlayAndChat));
    assert_eq!(ShareKind::from_code(-1), None);
    assert_eq!(ShareKind::from_code(3), None);

    assert_eq!(ShareKind::Watch.scopes(), &["join"]);
    assert_eq!(ShareKind::Play.scopes(), &["join", "input"]);
    assert_eq!(ShareKind::PlayAndChat.scopes(), &["join", "chat", "input"]);
}

#[test]
fn share_frame_trims_name_and_honors_boundary_lifetimes() -> Result<()> {
    let min_frame = share_frame(ShareKind::Watch, "  Ada  ", 1, 10_000)?;
    assert_eq!(
        min_frame,
        json!({
            "type": "attenuate",
            "name": "Ada",
            "scopes": ["join"],
            "expires_at": 10_000 + 3_600_000_u64,
        })
    );

    let exact_max_name = "é".repeat(MAX_FRIEND_NAME_CHARS);
    let max_frame = share_frame(
        ShareKind::PlayAndChat,
        &exact_max_name,
        MAX_SHARE_HOURS,
        500,
    )?;
    assert_eq!(max_frame["type"], "attenuate");
    assert_eq!(max_frame["name"], exact_max_name);
    assert_eq!(max_frame["scopes"], json!(["join", "chat", "input"]));
    assert_eq!(max_frame["expires_at"], 500 + MAX_SHARE_HOURS * 3_600_000);
    Ok(())
}

#[test]
fn share_frame_rejects_bad_names_lifetimes_and_overflow() {
    assert!(share_frame(ShareKind::Play, "", 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "   \t  ", 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada\nLovelace", 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada\rLovelace", 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada\0", 1, 0).is_err());
    assert!(
        share_frame(
            ShareKind::Play,
            &"a".repeat(MAX_FRIEND_NAME_CHARS + 1),
            1,
            0
        )
        .is_err()
    );

    assert!(share_frame(ShareKind::Watch, "Ada", 0, 1_000).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada", MAX_SHARE_HOURS + 1, 1_000).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada", 1, u64::MAX).is_err());
}

#[test]
fn shared_capability_parses_invite_and_rejects_invalid_replies() -> Result<()> {
    let ok = shared_capability(&json!({
        "type": "invite",
        "capability": "cap-secret-123",
        "display_name": "Ada",
        "participant_id": 7
    }))?;
    assert_eq!(
        ok,
        SharedCapability {
            capability: "cap-secret-123".to_owned(),
            display_name: "Ada".to_owned(),
        }
    );

    assert!(
        shared_capability(&json!({"type": "view", "capability": "c", "display_name": "Ada"}))
            .is_err()
    );
    assert!(
        shared_capability(&json!({"type": "invite", "capability": "", "display_name": "Ada"}))
            .is_err()
    );
    assert!(shared_capability(&json!({"type": "invite", "display_name": "Ada"})).is_err());
    assert!(shared_capability(&json!({"type": "invite", "capability": "c"})).is_err());
    Ok(())
}

#[test]
fn blob_put_frame_hashes_and_encodes_boundary_payloads() -> Result<()> {
    let hash_a = blob_hash(b"hello");
    let hash_b = blob_hash(b"hello");
    assert_eq!(hash_a, hash_b);
    assert_eq!(hash_a.len(), 64);
    assert!(hash_a.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')));

    let frame = blob_put_frame(b"hello")?;
    assert_eq!(frame["type"], "blob_put");
    assert_eq!(frame["hash"], hash_a);
    assert_eq!(frame["data_base64"], "aGVsbG8=");

    let one_byte = blob_put_frame(&[0x42])?;
    assert_eq!(one_byte["type"], "blob_put");
    assert_eq!(one_byte["data_base64"], "Qg==");

    let max_payload = vec![0xAB; MAX_BLOB_BYTES];
    let max_frame = blob_put_frame(&max_payload)?;
    assert_eq!(max_frame["type"], "blob_put");
    assert_eq!(max_frame["hash"], blob_hash(&max_payload));
    Ok(())
}

#[test]
fn blob_put_frame_rejects_empty_and_oversized_payloads() -> Result<()> {
    assert!(blob_put_frame(b"").is_err());

    let err = match blob_put_frame(&vec![0_u8; MAX_BLOB_BYTES + 1]) {
        Ok(_) => anyhow::bail!("expected oversize blob_put_frame to fail"),
        Err(e) => e,
    };
    ensure!(
        err.to_string().contains(&(MAX_BLOB_BYTES + 1).to_string()),
        "error should report offending byte count: {err}"
    );
    Ok(())
}

#[test]
fn blob_receipt_parses_and_rejects_malformed_frames() -> Result<()> {
    let receipt = blob_receipt(&json!({
        "type": "blob_stored",
        "hash": "0123456789abcdef",
        "size": 4096
    }))?;
    assert_eq!(
        receipt,
        BlobReceipt {
            hash: "0123456789abcdef".to_owned(),
            size: 4096,
        }
    );

    assert!(blob_receipt(&json!({"type": "invite", "hash": "ab", "size": 2})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "size": 2})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "hash": "ab"})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "hash": "ab", "size": "2"})).is_err());
    Ok(())
}
