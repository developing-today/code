//! Additive integration tests for `id_android_remote::blobs` and
//! `id_android_remote::chat` (Refs #32029, Refs #30232).

use std::error::Error;

use id_android_remote::blobs::{
    BlobReceipt, MAX_BLOB_BYTES, blob_hash, blob_put_frame, blob_receipt,
};
use id_android_remote::chat::{ChatLine, ChatLog, MAX_CHAT_BYTES, MAX_CHAT_LINES, chat_frame};
use serde_json::json;

#[test]
fn blobs_put_frame_and_receipt_enforce_size_hash_and_reply_contracts() -> Result<(), Box<dyn Error>>
{
    let payload = b"roc-android-blob";
    let frame = blob_put_frame(payload)?;
    assert_eq!(frame["type"], "blob_put");
    assert_eq!(frame["hash"], blob_hash(payload));
    assert_eq!(blob_hash(payload).len(), 64);

    // Exact MAX_BLOB_BYTES (4096) succeeds; empty and +1 fail locally.
    assert!(blob_put_frame(&vec![0x42; MAX_BLOB_BYTES]).is_ok());
    assert!(blob_put_frame(b"").is_err());
    assert!(blob_put_frame(&vec![0x42; MAX_BLOB_BYTES + 1]).is_err());

    let receipt = blob_receipt(&json!({
        "type": "blob_stored",
        "hash": blob_hash(payload),
        "size": 16_u64,
    }))?;
    assert_eq!(
        receipt,
        BlobReceipt {
            hash: blob_hash(payload),
            size: 16,
        }
    );
    assert!(blob_receipt(&json!({"type": "records", "hash": "ab", "size": 1})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "size": 1})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "hash": "ab"})).is_err());
    Ok(())
}

#[test]
fn chat_frame_trims_and_rejects_empty_control_and_oversize_lines() -> Result<(), Box<dyn Error>> {
    let ok = chat_frame("  ready to play  ")?;
    assert_eq!(ok, json!({"type": "chat", "text": "ready to play"}));

    let exact = "a".repeat(MAX_CHAT_BYTES);
    assert!(chat_frame(&exact).is_ok());

    assert!(chat_frame("   \t  ").is_err());
    assert!(chat_frame("line1\nline2").is_err());
    assert!(chat_frame("bell\x07char").is_err());
    assert!(chat_frame(&"a".repeat(MAX_CHAT_BYTES + 1)).is_err());
    Ok(())
}

#[test]
fn chat_log_folds_snapshots_dedups_sequences_scrubs_controls_and_caps_ring() {
    let mut log = ChatLog::default();
    assert!(log.lines().is_empty());
    assert!(!log.fold(&json!({"type": "screen", "rows": []})));

    let snap = json!({
        "type": "snapshot",
        "snapshot": {
            "participants": [
                {"id": 1, "display_name": "ada\tdev"},
                {"id": 2, "display_name": "grace"},
            ],
            "events": [
                {"sequence": 1, "participant_id": 1, "kind": {"kind": "join", "data": {}}},
                {"sequence": 2, "participant_id": 1, "kind": {"kind": "chat", "data": "hi\nworld"}},
            ],
        },
    });
    assert!(log.fold(&snap));
    assert_eq!(
        log.lines(),
        vec![ChatLine {
            sequence: 2,
            who: "ada dev".to_owned(),
            text: "hi world".to_owned(),
        }]
    );

    // Duplicate/older sequence is ignored.
    assert!(!log.fold(&json!({
        "type": "event",
        "event": {
            "sequence": 2,
            "participant_id": 2,
            "kind": {"kind": "chat", "data": "dup"},
        },
    })));

    // Unknown participant falls back to #id; missing participant_id falls back to "someone".
    assert!(log.fold(&json!({
        "type": "event",
        "event": {
            "sequence": 3,
            "participant_id": 99,
            "kind": {"kind": "chat", "data": "later joiner"},
        },
    })));
    assert!(log.fold(&json!({
        "type": "event",
        "event": {
            "sequence": 4,
            "kind": {"kind": "chat", "data": "x".repeat(520)},
        },
    })));

    let lines = log.lines();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[1].who, "#99");
    assert_eq!(lines[2].who, "someone");
    assert!(lines[2].text.ends_with('…'));
    assert_eq!(lines[2].text.chars().count(), 501);

    // Ring buffer caps at MAX_CHAT_LINES (50), evicting oldest entries.
    for seq in 5_u64..=80 {
        assert!(log.fold(&json!({
            "type": "event",
            "event": {
                "sequence": seq,
                "participant_id": 2,
                "kind": {"kind": "chat", "data": format!("msg-{seq}")},
            },
        })));
    }
    let capped = log.lines();
    assert_eq!(capped.len(), MAX_CHAT_LINES);
    assert_eq!(capped[0].sequence, 31);
    assert_eq!(capped[MAX_CHAT_LINES - 1].sequence, 80);

    // Fresh snapshot replaces the log cleanly.
    assert!(log.fold(&json!({
        "type": "snapshot",
        "snapshot": {"participants": [], "events": []},
    })));
    assert!(log.lines().is_empty());
}
