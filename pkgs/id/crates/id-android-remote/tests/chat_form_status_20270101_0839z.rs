//! Integration tests for `id_android_remote::chat` and `id_android_remote::form`.
//!
//! Refs #30232, #29878, #1831.

use id_android_remote::chat::{ChatLine, ChatLog, MAX_CHAT_BYTES, MAX_CHAT_LINES, chat_frame};
use id_android_remote::form::{FormStatus, presented_form};
use serde_json::{Value, json};

fn chat_event_frame(sequence: u64, participant_id: Option<u64>, text: &str) -> Value {
    let mut event = json!({
        "sequence": sequence,
        "kind": {"kind": "chat", "data": text},
    });
    if let Some(id) = participant_id {
        event["participant_id"] = json!(id);
    }
    json!({"type": "event", "event": event})
}

#[test]
fn chat_frame_trims_valid_lines_and_rejects_empty_control_or_oversize_input() {
    assert_eq!(MAX_CHAT_BYTES, 2048);
    assert_eq!(MAX_CHAT_LINES, 50);

    let trimmed = chat_frame("   hello android shell   ");
    assert!(trimmed.is_ok());
    if let Ok(frame) = trimmed {
        assert_eq!(frame["type"], "chat");
        assert_eq!(frame["text"], "hello android shell");
    }

    let max_ok = "a".repeat(MAX_CHAT_BYTES);
    assert!(chat_frame(&max_ok).is_ok());

    let too_long = "a".repeat(MAX_CHAT_BYTES + 1);
    for invalid in ["", "   \t  ", "line1\nline2", "beep\u{0007}boop", &too_long] {
        assert!(chat_frame(invalid).is_err());
    }
}

#[test]
fn chat_log_folds_snapshot_dedupes_sequences_and_caps_window() {
    let mut log = ChatLog::default();
    let initial = json!({
        "type": "snapshot",
        "snapshot": {
            "participants": [
                {"id": 1, "display_name": "Alice"}
            ],
            "events": [
                {
                    "sequence": 1,
                    "participant_id": 1,
                    "kind": {"kind": "chat", "data": "welcome"}
                }
            ]
        }
    });
    assert!(log.fold(&initial));
    assert_eq!(
        log.lines(),
        vec![ChatLine {
            sequence: 1,
            who: "Alice".to_owned(),
            text: "welcome".to_owned(),
        }]
    );

    // Duplicate or older sequences are ignored.
    assert!(!log.fold(&chat_event_frame(1, Some(1), "dup")));
    assert!(!log.fold(&chat_event_frame(0, Some(1), "old")));

    // Non-chat events advance sequence without emitting a chat line.
    assert!(!log.fold(&json!({
        "type": "event",
        "event": {"sequence": 2, "participant_id": 1, "kind": {"kind": "join"}}
    })));

    // Unknown participant falls back to #id; missing participant falls back to "someone".
    assert!(log.fold(&chat_event_frame(3, Some(99), "hello from 99")));
    assert!(log.fold(&chat_event_frame(4, None, "anon note")));

    let lines = log.lines();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[1].who, "#99");
    assert_eq!(lines[2].who, "someone");

    // Exceeding MAX_CHAT_LINES trims oldest entries, keeping newest last.
    for seq in 5..=(5 + MAX_CHAT_LINES as u64 + 5) {
        assert!(log.fold(&chat_event_frame(seq, Some(1), "msg")));
    }
    let capped = log.lines();
    assert_eq!(capped.len(), MAX_CHAT_LINES);
    assert_eq!(
        capped.last().map(|line| line.sequence),
        Some(5 + MAX_CHAT_LINES as u64 + 5)
    );

    // A rejoin snapshot clears prior state cleanly.
    let empty_rejoin = json!({
        "type": "snapshot",
        "snapshot": {
            "participants": [],
            "events": []
        }
    });
    assert!(log.fold(&empty_rejoin));
    assert!(log.lines().is_empty());
}

#[test]
fn form_status_parses_frames_and_formats_all_five_notice_states() {
    let accepted = FormStatus::from_frame(&json!({"form_id": "f1", "ok": true}));
    assert!(accepted.is_ok());
    if let Ok(status) = accepted {
        assert_eq!(status.form_id, "f1");
        assert!(status.ok);
        assert_eq!(status.notice(), "form accepted");
    }

    let retry_reason = FormStatus::from_frame(&json!({
        "form_id": "f1",
        "ok": false,
        "reason": "bad value",
        "presentation_token": "tok-2"
    }));
    assert!(retry_reason.is_ok());
    if let Ok(status) = retry_reason {
        assert_eq!(status.notice(), "form not accepted: bad value; try again");
    }

    let retry_error_fallback = FormStatus::from_frame(&json!({
        "form_id": "f1",
        "ok": false,
        "error": "rate limited",
        "presentation_token": "tok-3"
    }));
    assert!(retry_error_fallback.is_ok());
    if let Ok(status) = retry_error_fallback {
        assert_eq!(
            status.notice(),
            "form not accepted: rate limited; try again"
        );
    }

    let retry_no_reason = FormStatus::from_frame(&json!({
        "form_id": "f1",
        "ok": false,
        "presentation_token": "tok-4"
    }));
    assert!(retry_no_reason.is_ok());
    if let Ok(status) = retry_no_reason {
        assert_eq!(status.notice(), "form not accepted; try again");
    }

    let closed_reason = FormStatus::from_frame(&json!({
        "form_id": "f1",
        "ok": false,
        "reason": "expired"
    }));
    assert!(closed_reason.is_ok());
    if let Ok(status) = closed_reason {
        assert_eq!(status.notice(), "form closed: expired");
    }

    let closed_plain = FormStatus::from_frame(&json!({"form_id": "f1", "ok": false}));
    assert!(closed_plain.is_ok());
    if let Ok(status) = closed_plain {
        assert_eq!(status.notice(), "form closed by the host");
    }

    assert!(FormStatus::from_frame(&json!({"ok": true})).is_err());
    assert!(FormStatus::from_frame(&json!({"form_id": "f1"})).is_err());
    assert!(FormStatus::from_frame(&json!({"form_id": "f1", "ok": "yes"})).is_err());
}

#[test]
fn presented_form_rejects_non_form_surfaces() {
    assert!(presented_form(&json!({})).is_none());
    assert!(presented_form(&json!({"kind": "screen/1", "cells": []})).is_none());
}
