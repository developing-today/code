//! Integration tests for `id_android_remote::chat` (#30232): `chat_frame`
//! trimming, control-character and byte-length bounds, `ChatLog` snapshot/event
//! folding, sender resolution, deduplication, truncation, and ring eviction.

use anyhow::{Result, ensure};
use id_android_remote::chat::{ChatLine, ChatLog, MAX_CHAT_BYTES, MAX_CHAT_LINES, chat_frame};
use serde_json::{Value, json};

fn chat_event(sequence: u64, participant: Option<u64>, text: &str) -> Value {
    let mut ev = json!({
        "sequence": sequence,
        "kind": {"kind": "chat", "data": text},
    });
    if let Some(id) = participant {
        ev["participant_id"] = json!(id);
    }
    json!({"type": "event", "event": ev})
}

fn snapshot(events: Value) -> Value {
    json!({
        "type": "snapshot",
        "snapshot": {
            "world_id": "lobby",
            "current_sequence": 2,
            "oldest_retained_sequence": 1,
            "participants": [
                {"id": 1, "display_name": "ada"},
                {"id": 2, "display_name": "bo\u{0007}b"}
            ],
            "events": events,
        }
    })
}

#[test]
fn chat_frame_trims_valid_lines_and_rejects_empty_control_or_oversize() -> Result<()> {
    let frame = chat_frame("  hello world  ")?;
    assert_eq!(frame, json!({"type": "chat", "text": "hello world"}));

    // Exact MAX_CHAT_BYTES succeeds; +1 byte fails locally.
    let exact = "a".repeat(MAX_CHAT_BYTES);
    assert_eq!(chat_frame(&exact)?, json!({"type": "chat", "text": exact}));
    let too_long = "a".repeat(MAX_CHAT_BYTES + 1);
    ensure!(
        chat_frame(&too_long).is_err(),
        "oversize chat line must fail"
    );

    for bad in [
        "",
        "   ",
        "line1\nline2",
        "tab\there",
        "bell\u{0007}",
        "esc\u{001b}[31m",
    ] {
        ensure!(
            chat_frame(bad).is_err(),
            "invalid chat input {bad:?} must fail"
        );
    }
    Ok(())
}

#[test]
fn chat_log_folds_snapshot_names_fallbacks_dedup_and_non_chat_events() -> Result<()> {
    let mut log = ChatLog::default();
    assert!(log.lines().is_empty());

    let snap = snapshot(json!([
        {"sequence": 1, "participant_id": 0, "kind": {"kind": "program_installed", "data": {}}},
        {"sequence": 2, "participant_id": 2, "kind": {"kind": "chat", "data": "welcome"}}
    ]));
    assert!(log.fold(&snap));
    assert!(log.fold(&chat_event(3, Some(1), "hi")));
    assert!(log.fold(&chat_event(4, Some(42), "late joiner")));
    assert!(log.fold(&chat_event(5, None, "anon")));

    // Duplicate or out-of-order sequences and non-chat frames are ignored.
    assert!(!log.fold(&chat_event(5, Some(1), "repeat")));
    assert!(!log.fold(&chat_event(2, Some(1), "old")));
    assert!(!log.fold(&json!({"type": "view", "sequence": 6, "data": "x"})));

    assert_eq!(
        log.lines(),
        vec![
            ChatLine {
                sequence: 2,
                who: "bo b".to_owned(),
                text: "welcome".to_owned()
            },
            ChatLine {
                sequence: 3,
                who: "ada".to_owned(),
                text: "hi".to_owned()
            },
            ChatLine {
                sequence: 4,
                who: "#42".to_owned(),
                text: "late joiner".to_owned()
            },
            ChatLine {
                sequence: 5,
                who: "someone".to_owned(),
                text: "anon".to_owned()
            },
        ]
    );
    Ok(())
}

#[test]
fn chat_log_enforces_ring_cap_scrubs_control_chars_and_replaces_on_rejoin() -> Result<()> {
    let mut log = ChatLog::default();
    assert!(!log.fold(&snapshot(json!([]))));

    for seq in 1..=(MAX_CHAT_LINES as u64 + 10) {
        assert!(log.fold(&chat_event(seq, Some(1), &format!("msg-{seq}"))));
    }
    let lines = log.lines();
    assert_eq!(lines.len(), MAX_CHAT_LINES);
    assert_eq!(lines[0].sequence, 11);
    assert_eq!(
        lines[MAX_CHAT_LINES - 1].sequence,
        MAX_CHAT_LINES as u64 + 10
    );

    // Control characters become spaces and >500-char messages truncate with an ellipsis.
    let long_msg = format!("\u{001b}{}", "z".repeat(520));
    assert!(log.fold(&chat_event(MAX_CHAT_LINES as u64 + 11, Some(1), &long_msg)));
    let newest = log
        .lines()
        .pop()
        .ok_or_else(|| anyhow::anyhow!("expected newest chat line"))?;
    assert!(newest.text.starts_with(" zzz"));
    assert!(newest.text.ends_with('…'));
    assert_eq!(newest.text.chars().count(), 501);

    // Rejoin snapshot replaces the existing log cleanly.
    assert!(log.fold(&snapshot(json!([
        {"sequence": 1, "participant_id": 1, "kind": {"kind": "chat", "data": "fresh"}}
    ]))));
    assert_eq!(log.lines().len(), 1);
    assert_eq!(log.lines()[0].text, "fresh");
    Ok(())
}
