//! World chat for the Android shell (#30232): the TUI's chatroom panel
//! on the phone.
//!
//! - [`chat_frame`] builds a `chat` frame for one line the user typed,
//!   checked against the embedded shell contract and the world's default
//!   chat size before it is queued, so an oversize or empty line stays
//!   local with its reason.
//! - [`ChatLog`] folds the session's `snapshot` and `event` frames into
//!   the recent chat lines, each named by the participant's display name
//!   from the snapshot (or `#id` for someone who joined later), the way
//!   the TUI's chatroom names them. A rejoin delivers a fresh snapshot,
//!   which replaces the log, and an event already shown is not shown
//!   twice.

use std::collections::{BTreeMap, VecDeque};

use anyhow::{Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};

/// Most chat lines the app keeps and shows, newest last.
pub const MAX_CHAT_LINES: usize = 50;

/// The world default for one chat message, in bytes (`WorldLimits`'
/// `chat_bytes`). A world may set a lower limit; the host refuses a
/// longer line then.
pub const MAX_CHAT_BYTES: usize = 2048;

/// Most characters of one chat line the app shows; a longer line is
/// cut with an ellipsis.
const MAX_SHOWN_CHARS: usize = 500;

/// The `chat` frame for one line the user typed.
///
/// # Errors
///
/// When the line is empty after trimming, holds a control character,
/// is longer than [`MAX_CHAT_BYTES`], or the shell contract rejects the
/// frame.
pub fn chat_frame(text: &str) -> Result<Value> {
    let text = text.trim();
    ensure!(!text.is_empty(), "type a message first");
    ensure!(
        !text.chars().any(char::is_control),
        "a chat message is one line of text"
    );
    ensure!(
        text.len() <= MAX_CHAT_BYTES,
        "a chat message is at most {MAX_CHAT_BYTES} bytes"
    );
    let frame = json!({"type": "chat", "text": text});
    let kind = crate::check_client_frame(&frame)?;
    ensure!(kind == "chat", "built a {kind} frame for a chat message");
    Ok(frame)
}

/// One chat message as the app shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ChatLine {
    /// The world event's sequence.
    pub sequence: u64,
    /// The sender's display name, or `#id` when the snapshot did not
    /// name them.
    pub who: String,
    /// The message, without control characters.
    pub text: String,
}

/// The recent chat of one joined world.
#[derive(Clone, Debug, Default)]
pub struct ChatLog {
    participants: BTreeMap<u64, String>,
    lines: VecDeque<ChatLine>,
    last_sequence: Option<u64>,
}

impl ChatLog {
    /// Fold one server frame. Returns true when the shown lines changed.
    pub fn fold(&mut self, frame: &Value) -> bool {
        match frame.get("type").and_then(Value::as_str) {
            Some("snapshot") => {
                let snapshot = &frame["snapshot"];
                self.participants = snapshot["participants"]
                    .as_array()
                    .map(|list| {
                        list.iter()
                            .filter_map(|participant| {
                                Some((
                                    participant["id"].as_u64()?,
                                    clean(participant["display_name"].as_str()?),
                                ))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let had_lines = !self.lines.is_empty();
                self.lines.clear();
                self.last_sequence = None;
                let mut added = false;
                for event in snapshot["events"].as_array().into_iter().flatten() {
                    added |= self.push(event);
                }
                had_lines || added
            }
            Some("event") => self.push(&frame["event"]),
            _ => false,
        }
    }

    /// The lines to show, oldest first.
    #[must_use]
    pub fn lines(&self) -> Vec<ChatLine> {
        self.lines.iter().cloned().collect()
    }

    fn push(&mut self, event: &Value) -> bool {
        let Some(sequence) = event["sequence"].as_u64() else {
            return false;
        };
        if self.last_sequence.is_some_and(|last| sequence <= last) {
            return false;
        }
        self.last_sequence = Some(sequence);
        let kind = &event["kind"];
        if kind["kind"].as_str() != Some("chat") {
            return false;
        }
        let Some(text) = kind["data"].as_str() else {
            return false;
        };
        let who = event["participant_id"].as_u64().map_or_else(
            || "someone".to_owned(),
            |id| {
                self.participants
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| format!("#{id}"))
            },
        );
        self.lines.push_back(ChatLine {
            sequence,
            who,
            text: clean(text),
        });
        while self.lines.len() > MAX_CHAT_LINES {
            self.lines.pop_front();
        }
        true
    }
}

/// Text without control characters, cut to [`MAX_SHOWN_CHARS`].
fn clean(text: &str) -> String {
    let mut out: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_SHOWN_CHARS)
        .collect();
    if text.chars().count() > MAX_SHOWN_CHARS {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used)]

    use super::*;

    fn chat_event(sequence: u64, participant: u64, text: &str) -> Value {
        json!({"type": "event", "event": {
            "sequence": sequence, "participant_id": participant,
            "kind": {"kind": "chat", "data": text},
        }})
    }

    fn snapshot() -> Value {
        json!({"type": "snapshot", "snapshot": {
            "world_id": "lobby", "current_sequence": 2, "oldest_retained_sequence": 1,
            "participants": [{"id": 1, "display_name": "ada"}, {"id": 2, "display_name": "bo"}],
            "events": [
                {"sequence": 1, "participant_id": 0,
                 "kind": {"kind": "program_installed", "data": {}}},
                {"sequence": 2, "participant_id": 2, "kind": {"kind": "chat", "data": "hi all"}},
            ],
        }})
    }

    #[test]
    fn a_typed_line_is_a_contract_valid_chat_frame() {
        let frame = chat_frame("  see you at 3  ").expect("chat frame");
        assert_eq!(frame, json!({"type": "chat", "text": "see you at 3"}));
    }

    #[test]
    fn a_line_the_world_would_refuse_stays_local() {
        assert!(chat_frame("   ").is_err());
        assert!(chat_frame("two\nlines").is_err());
        assert!(chat_frame(&"x".repeat(MAX_CHAT_BYTES + 1)).is_err());
        assert!(chat_frame(&"x".repeat(MAX_CHAT_BYTES)).is_ok());
    }

    #[test]
    fn the_log_names_senders_from_the_snapshot() {
        let mut log = ChatLog::default();
        assert!(log.fold(&snapshot()));
        assert!(log.fold(&chat_event(3, 1, "hello")));
        assert!(log.fold(&chat_event(4, 9, "late joiner")));
        let shown: Vec<(String, String)> = log
            .lines()
            .into_iter()
            .map(|line| (line.who, line.text))
            .collect();
        assert_eq!(
            shown,
            vec![
                ("bo".to_owned(), "hi all".to_owned()),
                ("ada".to_owned(), "hello".to_owned()),
                ("#9".to_owned(), "late joiner".to_owned()),
            ]
        );
    }

    #[test]
    fn input_events_and_repeats_are_not_chat() {
        let mut log = ChatLog::default();
        log.fold(&snapshot());
        let input = json!({"type": "event", "event": {
            "sequence": 3, "participant_id": 1, "kind": {"kind": "input", "data": [104, 105]},
        }});
        assert!(!log.fold(&input));
        assert!(!log.fold(&chat_event(2, 2, "hi all")));
        assert!(!log.fold(&json!({"type": "view", "sequence": 3, "data": "x"})));
        assert_eq!(log.lines().len(), 1);
    }

    #[test]
    fn a_rejoin_snapshot_replaces_the_log_and_old_lines_drop_off() {
        let mut log = ChatLog::default();
        log.fold(&snapshot());
        for sequence in 3..(3 + MAX_CHAT_LINES as u64 + 5) {
            log.fold(&chat_event(sequence, 1, "spam"));
        }
        assert_eq!(log.lines().len(), MAX_CHAT_LINES);
        assert!(log.fold(&snapshot()));
        assert_eq!(log.lines().len(), 1);
        assert!(log.fold(&chat_event(3, 1, "\u{1b}[31mred")));
        assert_eq!(log.lines()[1].text, " [31mred");
    }
}
