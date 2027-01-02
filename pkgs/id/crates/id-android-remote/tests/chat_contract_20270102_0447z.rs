//! Contract tests for `id_android_remote::chat` (#30232).

use anyhow::{Result, ensure};
use id_android_remote::chat::{ChatLine, ChatLog, MAX_CHAT_BYTES, MAX_CHAT_LINES, chat_frame};
use id_android_remote::check_client_frame;
use serde_json::{Value, json};

fn chat_event(sequence: u64, participant_id: Option<u64>, text: &str) -> Value {
    let mut ev = json!({
        "sequence": sequence,
        "kind": { "kind": "chat", "data": text },
    });
    if let Some(pid) = participant_id {
        ev["participant_id"] = json!(pid);
    }
    json!({ "type": "event", "event": ev })
}

#[test]
fn chat_frame_enforces_trim_control_chars_and_utf8_byte_cap() -> Result<()> {
    let trimmed = chat_frame("   hello world   ")?;
    assert_eq!(trimmed, json!({ "type": "chat", "text": "hello world" }));
    assert_eq!(check_client_frame(&trimmed)?, "chat");

    for rejected in [
        "",
        "   ",
        "line1\nline2",
        "line1\rline2",
        "tab\there",
        "esc\u{001b}[31m",
        "nul\u{0000}byte",
        "del\u{007f}char",
    ] {
        ensure!(
            chat_frame(rejected).is_err(),
            "expected chat_frame to reject control/empty input"
        );
    }

    // 4-byte UTF-8 scalar repeated to hit MAX_CHAT_BYTES exactly (2048 = 512 * 4).
    let exact_utf8 = "\u{1F680}".repeat(MAX_CHAT_BYTES / 4);
    assert_eq!(exact_utf8.len(), MAX_CHAT_BYTES);
    let exact_frame = chat_frame(&exact_utf8)?;
    assert_eq!(check_client_frame(&exact_frame)?, "chat");

    let over_utf8 = format!("{exact_utf8}a");
    assert_eq!(over_utf8.len(), MAX_CHAT_BYTES + 1);
    ensure!(
        chat_frame(&over_utf8).is_err(),
        "expected chat_frame to reject payload exceeding MAX_CHAT_BYTES"
    );
    Ok(())
}

#[test]
fn chat_log_sanitizes_names_handles_missing_sender_and_truncates_long_text() {
    let mut log = ChatLog::default();
    let snap = json!({
        "type": "snapshot",
        "snapshot": {
            "world_id": "room-1",
            "current_sequence": 1,
            "oldest_retained_sequence": 1,
            "participants": [
                { "id": 1, "display_name": "ada\tbell" },
            ],
            "events": [],
        },
    });
    assert!(!log.fold(&snap));
    assert!(log.lines().is_empty());

    assert!(log.fold(&chat_event(2, Some(1), "hi\u{001b}there")));
    assert!(log.fold(&chat_event(3, None, "anon")));

    let exact_500 = "a".repeat(500);
    let over_500 = "b".repeat(505);
    assert!(log.fold(&chat_event(4, Some(42), &exact_500)));
    assert!(log.fold(&chat_event(5, Some(42), &over_500)));

    // Duplicate and out-of-order sequences are ignored.
    assert!(!log.fold(&chat_event(5, Some(1), "dup")));
    assert!(!log.fold(&chat_event(4, Some(1), "old")));

    // Non-chat events advance sequence tracking without adding chat lines.
    let non_chat = json!({
        "type": "event",
        "event": {
            "sequence": 6,
            "participant_id": 1,
            "kind": { "kind": "input", "data": [65] },
        },
    });
    assert!(!log.fold(&non_chat));
    // A chat event at sequence 6 is now rejected because sequence 6 was already seen.
    assert!(!log.fold(&chat_event(6, Some(1), "too late")));

    let lines = log.lines();
    assert_eq!(lines.len(), 4);
    assert_eq!(
        lines[0],
        ChatLine {
            sequence: 2,
            who: "ada bell".to_owned(),
            text: "hi there".to_owned(),
        }
    );
    assert_eq!(lines[1].who, "someone");
    assert_eq!(lines[1].text, "anon");
    assert_eq!(lines[2].who, "#42");
    assert_eq!(lines[2].text.chars().count(), 500);
    assert!(!lines[2].text.ends_with('…'));
    assert_eq!(lines[3].text.chars().count(), 501);
    assert!(lines[3].text.ends_with('…'));
}

#[test]
fn chat_log_rejoin_clears_participants_and_evicts_oldest_beyond_capacity() -> Result<()> {
    let mut log = ChatLog::default();
    let initial = json!({
        "type": "snapshot",
        "snapshot": {
            "participants": [{ "id": 7, "display_name": "grace" }],
            "events": [],
        },
    });
    assert!(!log.fold(&initial));

    let total = MAX_CHAT_LINES + 12;
    for seq in 1..=(total as u64) {
        assert!(log.fold(&chat_event(seq, Some(7), &format!("msg-{seq}"))));
    }
    let lines = log.lines();
    assert_eq!(lines.len(), MAX_CHAT_LINES);
    assert_eq!(lines[0].sequence, 13);
    assert_eq!(lines[0].who, "grace");
    assert_eq!(lines[MAX_CHAT_LINES - 1].sequence, total as u64);

    // Rejoin with empty snapshot clears lines and resets participant directory.
    let empty_rejoin = json!({
        "type": "snapshot",
        "snapshot": {
            "participants": [],
            "events": [],
        },
    });
    assert!(log.fold(&empty_rejoin));
    assert!(log.lines().is_empty());

    // Previously known participant #7 now falls back to "#7".
    assert!(log.fold(&chat_event(1, Some(7), "back")));
    let after_rejoin = log.lines();
    assert_eq!(after_rejoin.len(), 1);
    let serialized = serde_json::to_value(&after_rejoin[0])?;
    assert_eq!(
        serialized,
        json!({ "sequence": 1, "who": "#7", "text": "back" })
    );
    Ok(())
}
