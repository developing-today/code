//! Cross-platform parity tests for `id_android_remote::blobs` and
//! `id_android_remote::share` (#32029, #32141, #1831, #25105).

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
fn blob_put_frame_enforces_bounds_and_deterministic_content_hash() -> Result<()> {
    let payload = b"android-shell-blob-payload";
    let frame = blob_put_frame(payload)?;
    assert_eq!(frame["type"], "blob_put");
    assert_eq!(frame["hash"], blob_hash(payload));
    assert_eq!(blob_hash(payload).len(), 64);
    assert_eq!(blob_hash(payload), blob_hash(payload));

    // Exact ceiling is accepted.
    let at_limit = vec![0xab; MAX_BLOB_BYTES];
    let limit_frame = blob_put_frame(&at_limit)?;
    assert_eq!(limit_frame["hash"], blob_hash(&at_limit));

    // Empty and oversize payloads are refused locally before hitting the wire.
    ensure!(blob_put_frame(b"").is_err(), "empty blob must be rejected");
    ensure!(
        blob_put_frame(&vec![0xcd; MAX_BLOB_BYTES + 1]).is_err(),
        "oversize blob must be rejected"
    );
    Ok(())
}

#[test]
fn blob_receipt_validates_host_reply_fields() -> Result<()> {
    let ok = blob_receipt(&json!({
        "type": "blob_stored",
        "hash": "deadbeef",
        "size": 128
    }))?;
    assert_eq!(
        ok,
        BlobReceipt {
            hash: "deadbeef".to_owned(),
            size: 128,
        }
    );

    ensure!(
        blob_receipt(&json!({ "type": "event", "hash": "deadbeef", "size": 1 })).is_err(),
        "wrong frame type must be rejected"
    );
    ensure!(
        blob_receipt(&json!({ "type": "blob_stored", "size": 1 })).is_err(),
        "missing hash must be rejected"
    );
    ensure!(
        blob_receipt(&json!({ "type": "blob_stored", "hash": "deadbeef" })).is_err(),
        "missing size must be rejected"
    );
    ensure!(
        blob_receipt(&json!({ "type": "blob_stored", "hash": "deadbeef", "size": -1 })).is_err(),
        "negative size must be rejected"
    );
    Ok(())
}

#[test]
fn share_kind_and_share_frame_enforce_scopes_name_and_expiry_bounds() -> Result<()> {
    assert_eq!(ShareKind::from_code(0), Some(ShareKind::Watch));
    assert_eq!(ShareKind::from_code(1), Some(ShareKind::Play));
    assert_eq!(ShareKind::from_code(2), Some(ShareKind::PlayAndChat));
    assert_eq!(ShareKind::from_code(-1), None);
    assert_eq!(ShareKind::from_code(3), None);

    assert_eq!(ShareKind::Watch.scopes(), &["join"]);
    assert_eq!(ShareKind::Play.scopes(), &["join", "input"]);
    assert_eq!(ShareKind::PlayAndChat.scopes(), &["join", "chat", "input"]);

    let max_name = "a".repeat(MAX_FRIEND_NAME_CHARS);
    let frame = share_frame(
        ShareKind::PlayAndChat,
        &format!("  {max_name}  "),
        MAX_SHARE_HOURS,
        5_000,
    )?;
    assert_eq!(
        frame,
        json!({
            "type": "attenuate",
            "name": max_name,
            "scopes": ["join", "chat", "input"],
            "expires_at": 5_000 + MAX_SHARE_HOURS * 3_600_000,
        })
    );

    ensure!(
        share_frame(ShareKind::Watch, "   ", 1, 0).is_err(),
        "blank friend name must be rejected"
    );
    ensure!(
        share_frame(ShareKind::Watch, "bad\nname", 1, 0).is_err(),
        "control char in friend name must be rejected"
    );
    ensure!(
        share_frame(
            ShareKind::Watch,
            &"z".repeat(MAX_FRIEND_NAME_CHARS + 1),
            1,
            0
        )
        .is_err(),
        "overlong friend name must be rejected"
    );
    ensure!(
        share_frame(ShareKind::Watch, "Ada", 0, 0).is_err(),
        "zero-hour share must be rejected"
    );
    ensure!(
        share_frame(ShareKind::Watch, "Ada", MAX_SHARE_HOURS + 1, 0).is_err(),
        "share exceeding MAX_SHARE_HOURS must be rejected"
    );
    ensure!(
        share_frame(ShareKind::Watch, "Ada", 1, u64::MAX).is_err(),
        "overflowing share expiry must be rejected"
    );
    Ok(())
}

#[test]
fn shared_capability_validates_invite_reply_contract() -> Result<()> {
    let parsed = shared_capability(&json!({
        "type": "invite",
        "capability": "secret-cap-token",
        "display_name": "Grace"
    }))?;
    assert_eq!(
        parsed,
        SharedCapability {
            capability: "secret-cap-token".to_owned(),
            display_name: "Grace".to_owned(),
        }
    );

    ensure!(
        shared_capability(&json!({ "type": "view", "capability": "cap", "display_name": "Grace" }))
            .is_err(),
        "non-invite frame must be rejected"
    );
    ensure!(
        shared_capability(&json!({ "type": "invite", "capability": "", "display_name": "Grace" }))
            .is_err(),
        "empty capability must be rejected"
    );
    ensure!(
        shared_capability(&json!({ "type": "invite", "capability": "cap" })).is_err(),
        "missing display_name must be rejected"
    );
    Ok(())
}
