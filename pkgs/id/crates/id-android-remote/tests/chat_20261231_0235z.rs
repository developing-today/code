//! Additive contract tests for `id_android_remote::chat` (Refs #30232).

use id_android_remote::chat::{ChatLine, ChatLog, MAX_CHAT_BYTES, MAX_CHAT_LINES, chat_frame};
use serde_json::json;

#[test]
fn chat_frame_trims_valid_lines_and_enforces_bounds() -> Result<(), Box<dyn std::error::Error>> {
    let frame = chat_frame("  hello android shell  ")?;
    assert_eq!(frame["type"], json!("chat"));
    assert_eq!(frame["text"], json!("hello android shell"));

    // Exact MAX_CHAT_BYTES boundary succeeds.
    let exact = "a".repeat(MAX_CHAT_BYTES);
    let exact_frame = chat_frame(&exact)?;
    assert_eq!(exact_frame["text"].as_str(), Some(exact.as_str()));

    // Empty / whitespace-only, control characters, and oversize inputs are rejected.
    assert!(chat_frame("").is_err());
    assert!(chat_frame("   \t  ").is_err());
    assert!(chat_frame("line1\nline2").is_err());
    assert!(chat_frame("bell\x07char").is_err());
    let oversize = "b".repeat(MAX_CHAT_BYTES + 1);
    assert!(chat_frame(&oversize).is_err());
    Ok(())
}

#[test]
fn chat_log_folds_snapshot_resolves_names_and_deduplicates_sequences() {
    let mut log = ChatLog::default();
    assert!(log.lines().is_empty());

    let snapshot = json!({
        "type": "snapshot",
        "snapshot": {
            "participants": [
                {"id": 7, "display_name": "Ada\nLovelace"},
                {"id": 9, "display_name": "Grace"}
            ],
            "events": [
                {"sequence": 1, "participant_id": 7, "kind": {"kind": "chat", "data": "hi\tthere"}},
                {"sequence": 2, "participant_id": 9, "kind": {"kind": "cursor", "data": "ignored"}},
                {"sequence": 3, "participant_id": 42, "kind": {"kind": "chat", "data": "newcomer"}},
                {"sequence": 4, "kind": {"kind": "chat", "data": "anonymous"}}
            ]
        }
    });
    assert!(log.fold(&snapshot));
    assert_eq!(
        log.lines(),
        vec![
            ChatLine {
                sequence: 1,
                who: "Ada Lovelace".to_owned(),
                text: "hi there".to_owned(),
            },
            ChatLine {
                sequence: 3,
                who: "#42".to_owned(),
                text: "newcomer".to_owned(),
            },
            ChatLine {
                sequence: 4,
                who: "someone".to_owned(),
                text: "anonymous".to_owned(),
            },
        ]
    );

    // Duplicate or older sequences are ignored without mutating the log.
    let dup = json!({
        "type": "event",
        "event": {"sequence": 4, "participant_id": 7, "kind": {"kind": "chat", "data": "dup"}}
    });
    assert!(!log.fold(&dup));

    // Unrecognized frame types do not change state.
    assert!(!log.fold(&json!({"type": "pong"})));

    // Newer chat event appends cleanly.
    let fresh = json!({
        "type": "event",
        "event": {"sequence": 5, "participant_id": 9, "kind": {"kind": "chat", "data": "onward"}}
    });
    assert!(log.fold(&fresh));
    assert_eq!(log.lines().len(), 4);
    assert_eq!(log.lines().last().map(|l| l.who.as_str()), Some("Grace"));
}

#[test]
fn chat_log_evicts_past_max_lines_truncates_long_text_and_resets_on_rejoin() {
    let mut log = ChatLog::default();
    let total = MAX_CHAT_LINES + 10;
    for seq in 1..=(total as u64) {
        let ev = json!({
            "type": "event",
            "event": {
                "sequence": seq,
                "participant_id": 1,
                "kind": {"kind": "chat", "data": format!("msg-{seq}")}
            }
        });
        assert!(log.fold(&ev));
    }

    let lines = log.lines();
    assert_eq!(lines.len(), MAX_CHAT_LINES);
    assert_eq!(lines.first().map(|l| l.sequence), Some(11));
    assert_eq!(lines.last().map(|l| l.sequence), Some(total as u64));

    // Text exceeding 500 chars is truncated with a trailing ellipsis.
    let long_msg = "x".repeat(520);
    let long_ev = json!({
        "type": "event",
        "event": {
            "sequence": (total as u64) + 1,
            "participant_id": 1,
            "kind": {"kind": "chat", "data": long_msg}
        }
    });
    assert!(log.fold(&long_ev));
    if let Some(last) = log.lines().last() {
        assert!(last.text.ends_with('…'));
        assert_eq!(last.text.chars().count(), 501);
    } else {
        assert!(!log.lines().is_empty());
    }

    // Rejoin snapshot replaces previous lines and resets the sequence cursor.
    let rejoin = json!({
        "type": "snapshot",
        "snapshot": {
            "participants": [{"id": 1, "display_name": "Host"}],
            "events": [
                {"sequence": 1, "participant_id": 1, "kind": {"kind": "chat", "data": "fresh session"}}
            ]
        }
    });
    assert!(log.fold(&rejoin));
    assert_eq!(
        log.lines(),
        vec![ChatLine {
            sequence: 1,
            who: "Host".to_owned(),
            text: "fresh session".to_owned(),
        }]
    );
}
