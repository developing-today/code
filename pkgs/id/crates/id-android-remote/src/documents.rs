//! A joined world's documents for the Android shell (#30953): the TUI's
//! and the web shell's document viewer on the phone.
//!
//! A world host can serve public text documents (`.md`, `.markdown`,
//! `.txt`) from its blob store. The app lists their names a page at a
//! time and opens one to read.
//!
//! - [`documents_frame`] builds the `documents` listing for an optional
//!   name prefix and page cursor, and [`document_frame`] the `document`
//!   read for one name; both are checked against the embedded shell
//!   contract before they are sent.
//! - [`documents_page`] turns the host's `documents` reply into the
//!   names the app shows, and [`document_text`] turns a `document`
//!   reply into readable text.

use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Map, Value};

/// Most names of one page the app shows.
pub const MAX_DOCUMENT_NAMES: usize = 200;

/// Longest name, prefix or cursor the app sends, in bytes.
pub const MAX_NAME_BYTES: usize = 256;

/// Most characters of a document's text the app shows.
pub const MAX_DOCUMENT_CHARS: usize = 64 * 1024;

/// One line of text the app sends: trimmed, without control characters,
/// at most [`MAX_NAME_BYTES`]. Blank means none.
fn one_line(what: &str, value: Option<&str>) -> Result<Option<String>> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    ensure!(
        !value.chars().any(char::is_control),
        "a document {what} is one line of text"
    );
    ensure!(
        value.len() <= MAX_NAME_BYTES,
        "a document {what} is at most {MAX_NAME_BYTES} bytes"
    );
    Ok(Some(value.to_owned()))
}

fn checked(frame: Map<String, Value>, want: &str) -> Result<Value> {
    let frame = Value::Object(frame);
    let kind = crate::check_client_frame(&frame)?;
    ensure!(kind == want, "built a {kind} frame for a {want} request");
    Ok(frame)
}

/// The `documents` listing for the joined session.
///
/// `prefix` limits the page to names that start with it; `after` asks
/// for the page after a reply's `next_after`. Blank values mean none.
///
/// # Errors
///
/// When the prefix or cursor holds a control character or is longer
/// than [`MAX_NAME_BYTES`], or the shell contract rejects the frame.
pub fn documents_frame(
    capability: &str,
    prefix: Option<&str>,
    after: Option<&str>,
) -> Result<Value> {
    let mut frame = Map::new();
    frame.insert("type".to_owned(), Value::String("documents".to_owned()));
    frame.insert(
        "capability".to_owned(),
        Value::String(capability.to_owned()),
    );
    for (what, value) in [("prefix", prefix), ("after", after)] {
        if let Some(value) = one_line(what, value)? {
            frame.insert(what.to_owned(), Value::String(value));
        }
    }
    checked(frame, "documents")
}

/// The `document` read of one name for the joined session.
///
/// # Errors
///
/// When the name is blank, holds a control character or is longer than
/// [`MAX_NAME_BYTES`], or the shell contract rejects the frame.
pub fn document_frame(capability: &str, name: &str) -> Result<Value> {
    let name = one_line("name", Some(name))?.context("a document name is not blank")?;
    let mut frame = Map::new();
    frame.insert("type".to_owned(), Value::String("document".to_owned()));
    frame.insert(
        "capability".to_owned(),
        Value::String(capability.to_owned()),
    );
    frame.insert("name".to_owned(), Value::String(name));
    checked(frame, "document")
}

/// One page of document names as the app shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DocumentsPage {
    /// The name prefix the page was asked for, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    /// The names, in the host's order, at most [`MAX_DOCUMENT_NAMES`].
    pub names: Vec<String>,
    /// How many names the page held beyond the ones shown.
    pub hidden: usize,
    /// The cursor for the next page, when the host has more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_after: Option<String>,
}

/// The page a contract-checked `documents` reply carries.
///
/// Names the app could not send back as a `document` read (control
/// characters, over-long) are left out, since tapping them would fail.
///
/// # Errors
///
/// When the reply has no `names` array of strings.
pub fn documents_page(frame: &Value, prefix: Option<&str>) -> Result<DocumentsPage> {
    let all = frame["names"]
        .as_array()
        .context("documents reply has no names array")?;
    let mut names = Vec::new();
    let mut hidden = 0;
    for name in all {
        let name = name
            .as_str()
            .context("documents reply has a name that is not text")?;
        let sendable = !name.trim().is_empty()
            && name.len() <= MAX_NAME_BYTES
            && !name.chars().any(char::is_control);
        if sendable && names.len() < MAX_DOCUMENT_NAMES {
            names.push(name.to_owned());
        } else {
            hidden += 1;
        }
    }
    Ok(DocumentsPage {
        prefix: prefix
            .map(str::trim)
            .filter(|prefix| !prefix.is_empty())
            .map(str::to_owned),
        names,
        hidden,
        next_after: frame["next_after"].as_str().map(str::to_owned),
    })
}

/// One open document as the app shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DocumentText {
    /// The document's name.
    pub name: String,
    /// Its size in bytes, as the host reports it.
    pub size: u64,
    /// Its text: line breaks and tabs kept, carriage returns dropped,
    /// other control characters shown as spaces, cut to
    /// [`MAX_DOCUMENT_CHARS`].
    pub text: String,
    /// Whether the text was cut.
    pub cut: bool,
}

/// The text a contract-checked `document` reply carries.
///
/// # Errors
///
/// When the reply has no `name`, unsigned `size` or `text`.
pub fn document_text(frame: &Value) -> Result<DocumentText> {
    let name = frame["name"]
        .as_str()
        .context("document reply has no name")?;
    let size = frame["size"]
        .as_u64()
        .context("document reply has no unsigned size")?;
    let raw = frame["text"]
        .as_str()
        .context("document reply has no text")?;
    let mut text = String::new();
    let mut shown = 0;
    let mut cut = false;
    for c in raw.chars().filter(|c| *c != '\r') {
        if shown == MAX_DOCUMENT_CHARS {
            cut = true;
            break;
        }
        text.push(if c != '\n' && c != '\t' && c.is_control() {
            ' '
        } else {
            c
        });
        shown += 1;
    }
    Ok(DocumentText {
        name: name.chars().filter(|c| !c.is_control()).collect(),
        size,
        text,
        cut,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use serde_json::json;

    #[test]
    fn listing_frames_omit_blanks_and_refuse_control_characters() {
        let frame = documents_frame("cap", Some("  "), None).unwrap();
        assert_eq!(frame, json!({"type": "documents", "capability": "cap"}));
        let frame = documents_frame("cap", Some(" gu "), Some("guide.md")).unwrap();
        assert_eq!(
            frame,
            json!({"type": "documents", "capability": "cap", "prefix": "gu", "after": "guide.md"})
        );
        assert!(documents_frame("cap", Some("a\nb"), None).is_err());
        assert!(documents_frame("cap", None, Some(&"x".repeat(MAX_NAME_BYTES + 1))).is_err());
    }

    #[test]
    fn a_read_names_one_document() {
        assert_eq!(
            document_frame("cap", " notes.txt ").unwrap(),
            json!({"type": "document", "capability": "cap", "name": "notes.txt"})
        );
        assert!(document_frame("cap", "  ").is_err());
        assert!(document_frame("cap", "a\tb.md").is_err());
    }

    #[test]
    fn a_page_keeps_sendable_names_and_its_cursor() {
        let frame = json!({
            "type": "documents",
            "names": ["guide.md", "bad\nname.md", "notes.txt"],
            "next_after": "notes.txt"
        });
        let page = documents_page(&frame, Some(" ")).unwrap();
        assert_eq!(page.names, ["guide.md", "notes.txt"]);
        assert_eq!(page.hidden, 1);
        assert_eq!(page.prefix, None);
        assert_eq!(page.next_after.as_deref(), Some("notes.txt"));
        assert!(documents_page(&json!({"type": "documents"}), None).is_err());
    }

    #[test]
    fn a_page_shows_at_most_its_limit() {
        let names: Vec<String> = (0..MAX_DOCUMENT_NAMES + 3)
            .map(|i| format!("d{i:04}.md"))
            .collect();
        let page = documents_page(&json!({"type": "documents", "names": names}), None).unwrap();
        assert_eq!(page.names.len(), MAX_DOCUMENT_NAMES);
        assert_eq!(page.hidden, 3);
        assert_eq!(page.next_after, None);
    }

    #[test]
    fn document_text_keeps_lines_and_drops_other_controls() {
        let frame = json!({
            "type": "document",
            "name": "guide.md",
            "size": 16,
            "text": "# guide\r\nhi\u{7}\tthere"
        });
        let doc = document_text(&frame).unwrap();
        assert_eq!(doc.name, "guide.md");
        assert_eq!(doc.size, 16);
        assert_eq!(doc.text, "# guide\nhi \tthere");
        assert!(!doc.cut);
        let long = json!({
            "type": "document", "name": "big.txt", "size": 70000,
            "text": "x".repeat(MAX_DOCUMENT_CHARS + 5)
        });
        let doc = document_text(&long).unwrap();
        assert!(doc.cut);
        assert_eq!(doc.text.chars().count(), MAX_DOCUMENT_CHARS);
        assert!(document_text(&json!({"type": "document", "name": "a.md"})).is_err());
    }
}
