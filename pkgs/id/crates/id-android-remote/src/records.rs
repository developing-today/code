//! A joined world's records for the Android shell (#30665): the TUI's
//! record selector on the phone.
//!
//! A world program can project structured records, a JSON object of
//! record keys to values. The TUI lists them in its selector panel; the
//! Android app lists them on request, a page at a time.
//!
//! - [`records_frame`] builds the `records` query for an optional key
//!   prefix and page cursor, checked against the embedded shell
//!   contract before it is sent.
//! - [`records_page`] turns the host's `records` reply into rows the
//!   app shows: keys in order, each value as its text (a string as
//!   itself, anything else as compact JSON), without control characters
//!   and cut to a readable length, and whether another page follows.

use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Map, Value};

/// Most rows of one page the app shows.
pub const MAX_RECORD_ROWS: usize = 200;

/// Longest key prefix the app sends, in bytes.
pub const MAX_PREFIX_BYTES: usize = 256;

/// Most characters of one key or value the app shows.
const MAX_SHOWN_CHARS: usize = 200;

/// The `records` query for the joined session.
///
/// `prefix` limits the page to keys that start with it; `after` asks
/// for the page after a reply's `next_after`. Blank values mean none.
///
/// # Errors
///
/// When the prefix or cursor holds a control character or is longer
/// than [`MAX_PREFIX_BYTES`], or the shell contract rejects the frame.
pub fn records_frame(capability: &str, prefix: Option<&str>, after: Option<&str>) -> Result<Value> {
    let mut frame = Map::new();
    frame.insert("type".to_owned(), Value::String("records".to_owned()));
    frame.insert(
        "capability".to_owned(),
        Value::String(capability.to_owned()),
    );
    for (name, value) in [("prefix", prefix), ("after", after)] {
        let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
            continue;
        };
        ensure!(
            !value.chars().any(char::is_control),
            "a record {name} is one line of text"
        );
        ensure!(
            value.len() <= MAX_PREFIX_BYTES,
            "a record {name} is at most {MAX_PREFIX_BYTES} bytes"
        );
        frame.insert(name.to_owned(), Value::String(value.to_owned()));
    }
    let frame = Value::Object(frame);
    let kind = crate::check_client_frame(&frame)?;
    ensure!(
        kind == "records",
        "built a {kind} frame for a records query"
    );
    Ok(frame)
}

/// One record as the app shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RecordRow {
    /// The record's key.
    pub key: String,
    /// The record's value as text.
    pub value: String,
}

/// One page of records as the app shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RecordsPage {
    /// The world sequence the records reflect.
    pub sequence: u64,
    /// The key prefix the page was asked for, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    /// The rows, keys in order, at most [`MAX_RECORD_ROWS`].
    pub rows: Vec<RecordRow>,
    /// How many records the page held beyond the rows shown.
    pub hidden: usize,
    /// The cursor for the next page, when the host has more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_after: Option<String>,
}

/// The page a contract-checked `records` reply carries.
///
/// # Errors
///
/// When the reply has no unsigned `sequence` or no `records` object.
pub fn records_page(frame: &Value, prefix: Option<&str>) -> Result<RecordsPage> {
    let sequence = frame["sequence"]
        .as_u64()
        .context("records reply has no unsigned sequence")?;
    let records = frame["records"]
        .as_object()
        .context("records reply has no records object")?;
    let mut keys: Vec<&String> = records.keys().collect();
    keys.sort();
    let rows: Vec<RecordRow> = keys
        .iter()
        .take(MAX_RECORD_ROWS)
        .map(|key| RecordRow {
            key: clean(key),
            value: clean(&match &records[*key] {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            }),
        })
        .collect();
    Ok(RecordsPage {
        sequence,
        prefix: prefix
            .map(str::trim)
            .filter(|prefix| !prefix.is_empty())
            .map(str::to_owned),
        hidden: keys.len() - rows.len(),
        rows,
        next_after: frame["next_after"].as_str().map(str::to_owned),
    })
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

    use serde_json::json;

    use super::*;

    #[test]
    fn a_query_is_a_contract_valid_records_frame() {
        let all = records_frame("cap", None, Some("  ")).expect("records frame");
        assert_eq!(all, json!({"type": "records", "capability": "cap"}));
        let page = records_frame("cap", Some(" score/ "), Some("score/b")).unwrap();
        assert_eq!(page["prefix"], "score/");
        assert_eq!(page["after"], "score/b");
    }

    #[test]
    fn a_bad_prefix_stays_local() {
        assert!(records_frame("cap", Some("a\nb"), None).is_err());
        assert!(records_frame("cap", Some(&"p".repeat(MAX_PREFIX_BYTES + 1)), None).is_err());
    }

    #[test]
    fn a_reply_becomes_sorted_rows() {
        let reply = json!({
            "type": "records", "sequence": 7, "next_after": "score/c",
            "records": {"score/b": 3, "score/a": "ada\u{1b}[1m", "board": {"cells": [1, 2]}},
        });
        let page = records_page(&reply, Some("score/")).unwrap();
        assert_eq!(page.sequence, 7);
        assert_eq!(page.prefix.as_deref(), Some("score/"));
        assert_eq!(page.next_after.as_deref(), Some("score/c"));
        assert_eq!(page.hidden, 0);
        let shown: Vec<(&str, &str)> = page
            .rows
            .iter()
            .map(|row| (row.key.as_str(), row.value.as_str()))
            .collect();
        assert_eq!(
            shown,
            vec![
                ("board", "{\"cells\":[1,2]}"),
                ("score/a", "ada [1m"),
                ("score/b", "3"),
            ]
        );
    }

    #[test]
    fn a_large_page_is_bounded() {
        let records: Map<String, Value> = (0..MAX_RECORD_ROWS + 5)
            .map(|index| (format!("k{index:04}"), json!("x".repeat(500))))
            .collect();
        let reply = json!({"type": "records", "sequence": 1, "records": records});
        let page = records_page(&reply, None).unwrap();
        assert_eq!(page.rows.len(), MAX_RECORD_ROWS);
        assert_eq!(page.hidden, 5);
        assert!(page.rows[0].value.ends_with('…'));
        assert!(records_page(&json!({"type": "records", "records": {}}), None).is_err());
    }
}
