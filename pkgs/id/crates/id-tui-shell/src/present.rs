//! Three-panel text projection for the TUI shell (#12818, issue #1071).
//!
//! The statement's `text_and_form` presentation is a deterministic
//! text projection across three panels: the room/object selector, the
//! room/document, and the chatroom. [`project`] builds all three from a
//! folded [`Session`] and nothing else, so the same fold always yields
//! the same lines. The ratatui layer draws these lines; it adds layout,
//! not content.
//!
//! Every line is escape-free: control characters from the host (chat
//! text, record values, surface projections) are replaced with U+FFFD
//! before they reach a panel, so a host frame can never move the
//! terminal's cursor or change its modes.
//!
//! - **Selector:** the last `records` reply, one line per record in key
//!   order, then the entities the session's `entity_input` events
//!   touched.
//! - **Document:** the presented view. A view with a surface the shell
//!   understands shows that surface's own text projection (a form shows
//!   its fields and actions); otherwise the view's `data` text, the same
//!   fallback rule the terminal shell follows. While the view presents a
//!   form, the host's last `form_result_status` for that form follows it,
//!   and while the form is in force, how to answer it.
//! - **Chat:** the durable events since the last snapshot, oldest first,
//!   each named by sequence and by the participant's display name from
//!   the snapshot.

use id::world_presentation::{SemanticElement, SemanticNode, SemanticSurface, WorldSurface};
use serde_json::Value;

use crate::form;
use crate::session::Session;

/// Shown in the selector before any `records` reply has arrived.
pub const NO_RECORDS: &str = "(no records yet)";

/// Shown in the document before any view has arrived.
pub const NO_VIEW: &str = "(no view yet)";

/// Shown in the document when a reconnect could not prove continuity:
/// the shell holds no view until the host's fresh snapshot arrives.
pub const DIVERGED: &str = "(history diverged: waiting for a fresh snapshot)";

/// Shown in the chat before any event has been folded.
pub const NO_MESSAGES: &str = "(no messages yet)";

/// The three panels' lines, top to bottom within each panel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Panels {
    /// Room/object selector.
    pub selector: Vec<String>,
    /// Room/document: the presented view.
    pub document: Vec<String>,
    /// Chatroom: the folded events.
    pub chat: Vec<String>,
    /// Number of interactive fields in the document's active form.
    pub form_field_count: usize,
}

impl Panels {
    /// Whether the projected document currently presents an interactive form.
    #[must_use]
    pub const fn has_active_form(&self) -> bool {
        self.form_field_count > 0
    }

    /// Total projected lines across selector, document, and chat panels.
    #[must_use]
    pub fn total_lines(&self) -> usize {
        self.selector.len() + self.document.len() + self.chat.len()
    }

    /// Whether all three panels have zero projected lines.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.selector.is_empty() && self.document.is_empty() && self.chat.is_empty()
    }
}

/// Interactive native table view extracted from a `semantic/1` or `semantic/2`
/// `<table>` element, supporting column sorting (`s`), filtering (`/`), and
/// text search in the TUI document panel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SemanticTableView {
    /// Optional table title from `attrs.title`.
    pub title: Option<String>,
    /// Column header labels.
    pub headers: Vec<String>,
    /// Data rows (each aligned to `headers` where present).
    pub rows: Vec<Vec<String>>,
    /// Currently sorted column index, if any.
    pub sort_col: Option<usize>,
    /// Sort direction (`true` = ascending, `false` = descending).
    pub sort_asc: bool,
    /// Active case-insensitive substring filter query (toggled via `/`).
    pub filter_query: String,
    /// Active case-insensitive substring search query.
    pub search_query: String,
}

impl SemanticTableView {
    /// Extract the first `table` element from `surface`, if one exists.
    #[must_use]
    pub fn from_semantic(surface: &SemanticSurface) -> Option<Self> {
        let table = find_first_table(&surface.root)?;
        let title = table
            .attrs
            .get("title")
            .and_then(Value::as_str)
            .map(escape_free);
        let mut headers = Vec::new();
        let mut rows = Vec::new();

        for child in &table.children {
            let SemanticNode::Element(row_el) = child else {
                continue;
            };
            if row_el.kind != "row" {
                continue;
            }
            let mut is_header = false;
            let mut cells = Vec::new();
            for cell_node in &row_el.children {
                let SemanticNode::Element(cell_el) = cell_node else {
                    continue;
                };
                if cell_el.kind != "cell" {
                    continue;
                }
                if cell_el.attrs.get("kind").and_then(Value::as_str) == Some("header") {
                    is_header = true;
                }
                cells.push(escape_free(&collect_semantic_text(cell_el)));
            }
            if is_header && headers.is_empty() {
                headers = cells;
            } else if !cells.is_empty() {
                rows.push(cells);
            }
        }

        if headers.is_empty() && rows.is_empty() {
            return None;
        }
        Some(Self {
            title,
            headers,
            rows,
            sort_col: None,
            sort_asc: true,
            filter_query: String::new(),
            search_query: String::new(),
        })
    }

    /// Cycle sort state across columns (`None` -> col 0 asc -> col 0 desc -> col 1 asc ...).
    pub fn cycle_sort(&mut self) {
        let col_count = self
            .headers
            .len()
            .max(self.rows.iter().map(Vec::len).max().unwrap_or(0));
        if col_count == 0 {
            self.sort_col = None;
            return;
        }
        match self.sort_col {
            None => {
                self.sort_col = Some(0);
                self.sort_asc = true;
            }
            Some(col) if self.sort_asc => {
                self.sort_col = Some(col);
                self.sort_asc = false;
            }
            Some(col) if col + 1 < col_count => {
                self.sort_col = Some(col + 1);
                self.sort_asc = true;
            }
            Some(_) => {
                self.sort_col = None;
                self.sort_asc = true;
            }
        }
    }

    /// Set the active row filter query (case-insensitive substring match).
    pub fn set_filter(&mut self, query: impl Into<String>) {
        self.filter_query = escape_free(&query.into());
    }

    /// Set the active row search query (case-insensitive substring match).
    pub fn set_search(&mut self, query: impl Into<String>) {
        self.search_query = escape_free(&query.into());
    }

    /// Return rows matching both filter and search queries, ordered by `sort_col`.
    #[must_use]
    pub fn visible_rows(&self) -> Vec<&[String]> {
        let filter_needle = self.filter_query.trim().to_lowercase();
        let search_needle = self.search_query.trim().to_lowercase();
        let mut matched: Vec<&[String]> = self
            .rows
            .iter()
            .map(Vec::as_slice)
            .filter(|row| {
                let matches_filter = filter_needle.is_empty()
                    || row
                        .iter()
                        .any(|cell| cell.to_lowercase().contains(&filter_needle));
                let matches_search = search_needle.is_empty()
                    || row
                        .iter()
                        .any(|cell| cell.to_lowercase().contains(&search_needle));
                matches_filter && matches_search
            })
            .collect();

        if let Some(col) = self.sort_col {
            matched.sort_by(|a, b| {
                let lhs = a.get(col).map_or("", String::as_str);
                let rhs = b.get(col).map_or("", String::as_str);
                let cmp = compare_table_cells(lhs, rhs);
                if self.sort_asc { cmp } else { cmp.reverse() }
            });
        }
        matched
    }

    /// Render the table into escape-free terminal lines honoring `unicode`.
    #[must_use]
    pub fn render_lines(&self, unicode: bool) -> Vec<String> {
        let mut lines = Vec::new();
        let (h, v, corner) = if unicode {
            ("─", "│", "┼")
        } else {
            ("-", "|", "+")
        };
        let (asc_mark, desc_mark) = if unicode { (" ▲", " ▼") } else { (" ^", " v") };
        if let Some(title) = &self.title {
            lines.push(format!("[Table: {title}]"));
        }
        let rows = self.visible_rows();
        let col_count = self
            .headers
            .len()
            .max(rows.iter().map(|r| r.len()).max().unwrap_or(0));
        if col_count == 0 {
            lines.push("(empty table)".to_owned());
            return lines;
        }
        let mut header_labels: Vec<String> = (0..col_count)
            .map(|idx| {
                let base = self.headers.get(idx).cloned().unwrap_or_default();
                if self.sort_col == Some(idx) {
                    format!("{base}{}", if self.sort_asc { asc_mark } else { desc_mark })
                } else {
                    base
                }
            })
            .collect();
        let mut widths: Vec<usize> = header_labels
            .iter()
            .map(|lbl| lbl.chars().count().max(1))
            .collect();
        for row in &rows {
            for (idx, cell) in row.iter().enumerate() {
                if let Some(w) = widths.get_mut(idx) {
                    *w = (*w).max(cell.chars().count());
                }
            }
        }
        if !self.headers.is_empty() {
            let header_line: Vec<String> = header_labels
                .drain(..)
                .enumerate()
                .map(|(idx, lbl)| format!("{lbl:width$}", width = widths[idx]))
                .collect();
            lines.push(header_line.join(&format!(" {v} ")));
            let rule: Vec<String> = widths.iter().map(|&w| h.repeat(w)).collect();
            lines.push(rule.join(&format!("{h}{corner}{h}")));
        }
        for row in &rows {
            let row_line: Vec<String> = (0..col_count)
                .map(|idx| {
                    let cell = row.get(idx).map_or("", String::as_str);
                    format!("{cell:width$}", width = widths[idx])
                })
                .collect();
            lines.push(row_line.join(&format!(" {v} ")));
        }
        let mut status = format!(
            "Table ({}/{} rows) [s:sort /:filter]",
            rows.len(),
            self.rows.len()
        );
        if !self.filter_query.is_empty() {
            status.push_str(&format!(" filter=\"{}\"", self.filter_query));
        }
        if !self.search_query.is_empty() {
            status.push_str(&format!(" search=\"{}\"", self.search_query));
        }
        lines.push(status);
        lines
    }
}

fn find_first_table(node: &SemanticNode) -> Option<&SemanticElement> {
    let SemanticNode::Element(el) = node else {
        return None;
    };
    if el.kind == "table" {
        return Some(el);
    }
    for child in &el.children {
        if let Some(found) = find_first_table(child) {
            return Some(found);
        }
    }
    None
}

fn collect_semantic_text(el: &SemanticElement) -> String {
    let mut parts = Vec::new();
    if let Some(t) = &el.text
        && !t.trim().is_empty()
    {
        parts.push(t.trim().to_owned());
    }
    for child in &el.children {
        match child {
            SemanticNode::TextFragment(t) if !t.trim().is_empty() => {
                parts.push(t.trim().to_owned());
            }
            SemanticNode::Element(sub) => {
                let sub_text = collect_semantic_text(sub);
                if !sub_text.is_empty() {
                    parts.push(sub_text);
                }
            }
            SemanticNode::TextFragment(_) => {}
        }
    }
    parts.join(" ")
}

/// Lower a [`SemanticSurface`] to escape-free terminal lines honoring
/// `unicode` (`─`/`•` vs `-`/`*`).
#[must_use]
pub fn lower_semantic_terminal(surface: &SemanticSurface, unicode: bool) -> Vec<String> {
    let mut lines = Vec::new();
    let rule_char = if unicode { "─" } else { "-" };
    let bullet = if unicode { "•" } else { "*" };
    if !surface.title.trim().is_empty() {
        let title = escape_free(surface.title.trim());
        let width = title.chars().count().clamp(4, 60);
        lines.push(title);
        lines.push(rule_char.repeat(width));
    }
    for raw_line in surface.text_projection().lines() {
        let clean = escape_free(raw_line);
        if lines.first().is_some_and(|first| first == &clean) {
            continue;
        }
        if let Some(rest) = clean.strip_prefix("- ") {
            lines.push(format!("{bullet} {rest}"));
        } else {
            lines.push(clean);
        }
    }
    lines
}

/// Project a folded session onto the three panels.
#[must_use]
pub fn project(session: &Session) -> Panels {
    project_with_caps(session, true, None)
}

/// Project a folded session onto the three panels honoring terminal `unicode`
/// capability and any active [`SemanticTableView`].
#[must_use]
pub fn project_with_caps(
    session: &Session,
    unicode: bool,
    table_view: Option<&SemanticTableView>,
) -> Panels {
    Panels {
        selector: selector_lines(session),
        document: document_lines_with_caps(session, unicode, table_view),
        chat: chat_lines(session),
        form_field_count: form::active(session).map_or(0, |form| form.fields.len()),
    }
}

/// Replace terminal control characters with U+FFFD and omit explicit
/// directional formatting controls. Ordinary RTL script is preserved.
#[must_use]
pub fn escape_free(text: &str) -> String {
    text.chars()
        .filter(|c| !matches!(*c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'))
        .map(|c| if c.is_control() { '\u{FFFD}' } else { c })
        .collect()
}

/// Whether `text` is already free of terminal control characters and
/// explicit directional override controls.
#[must_use]
pub fn is_escape_free(text: &str) -> bool {
    text.chars()
        .all(|c| !c.is_control() && !matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'))
}

/// Split multi-line text into escape-free lines.
fn lines_of(text: &str) -> impl Iterator<Item = String> + '_ {
    text.lines().map(escape_free)
}

/// A record value as one line: strings verbatim, anything else as
/// compact JSON.
fn value_text(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned)
}

/// The room/object selector's lines.
#[must_use]
pub fn selector_lines(session: &Session) -> Vec<String> {
    let mut lines = Vec::new();
    match session
        .records()
        .and_then(|frame| frame["records"].as_object())
    {
        Some(records) if !records.is_empty() => {
            let mut keys: Vec<&String> = records.keys().collect();
            keys.sort();
            for key in keys {
                lines.push(escape_free(&format!(
                    "{key}  {}",
                    value_text(&records[key.as_str()])
                )));
            }
        }
        _ => lines.push(NO_RECORDS.to_owned()),
    }
    if let Some(after) = session
        .records()
        .and_then(|frame| frame["next_after"].as_str())
    {
        lines.push(escape_free(&format!("more after {after}")));
    }
    let mut objects: Vec<&str> = session
        .events()
        .iter()
        .filter(|event| event["kind"]["kind"] == "entity_input")
        .filter_map(|event| event["kind"]["data"]["entity_ref"].as_str())
        .collect();
    objects.sort_unstable();
    objects.dedup();
    for object in objects {
        lines.push(escape_free(&format!("object {object}")));
    }
    lines
}

/// The room/document's lines.
#[must_use]
pub fn document_lines(session: &Session) -> Vec<String> {
    document_lines_with_caps(session, true, None)
}

fn document_lines_with_caps(
    session: &Session,
    unicode: bool,
    table_view: Option<&SemanticTableView>,
) -> Vec<String> {
    let mut lines: Vec<String> = match session.view() {
        Some(view) => {
            let surface = view
                .get("surface")
                .filter(|surface| !surface.is_null())
                .and_then(|surface| serde_json::from_value::<WorldSurface>(surface.clone()).ok());
            match surface {
                Some(WorldSurface::Semantic(semantic)) => {
                    let mut out = lower_semantic_terminal(&semantic, unicode);
                    if let Some(table) = table_view {
                        out.push(String::new());
                        out.extend(table.render_lines(unicode));
                    }
                    out
                }
                Some(surface) => lines_of(&surface.text_projection()).collect(),
                None => lines_of(view["data"].as_str().unwrap_or_default()).collect(),
            }
        }
        None if session.diverged() => vec![DIVERGED.to_owned()],
        None => vec![NO_VIEW.to_owned()],
    };
    let presented_form = session
        .view()
        .and_then(|view| view["surface"]["form_id"].as_str());
    if let Some(status) = session
        .last_form_status()
        .filter(|status| presented_form.is_some() && status["form_id"].as_str() == presented_form)
    {
        let form = status["form_id"].as_str().unwrap_or_default();
        let line = if status["ok"].as_bool() == Some(true) {
            format!("form {form}: accepted")
        } else {
            let why = status["error"]
                .as_str()
                .or_else(|| status["reason"].as_str())
                .unwrap_or("no reason given");
            format!("form {form}: rejected: {why}")
        };
        lines.push(String::new());
        lines.push(escape_free(&line));
    }
    if form::active(session).is_some() {
        lines.push(String::new());
        lines.push(form::ANSWER_HINT.to_owned());
    }
    lines
}

/// The display name for a participant: the snapshot's name, `host` for
/// host-authored events (participant 0), otherwise `#<id>`.
fn participant_name(session: &Session, id: Option<u64>) -> String {
    match id {
        Some(0) => "host".to_owned(),
        Some(id) => session
            .participants()
            .get(&id)
            .cloned()
            .unwrap_or_else(|| format!("#{id}")),
        None => "someone".to_owned(),
    }
}

/// One folded event as one chat line.
pub(crate) fn event_line(session: &Session, event: &Value) -> String {
    let sequence = event["sequence"].as_u64().unwrap_or_default();
    let who = participant_name(session, event["participant_id"].as_u64());
    let kind = &event["kind"];
    let data = &kind["data"];
    let what = match kind["kind"].as_str().unwrap_or_default() {
        "chat" => format!("{who}: {}", data.as_str().unwrap_or_default()),
        "input" => match data.as_array().map_or(0, Vec::len) {
            1 => format!("{who} sent input (1 byte)"),
            bytes => format!("{who} sent input ({bytes} bytes)"),
        },
        "entity_input" => format!(
            "{who} acted on {}",
            data["entity_ref"].as_str().unwrap_or_default()
        ),
        "notification" => format!("notice: {}", data["text"].as_str().unwrap_or_default()),
        "system" => "system event".to_owned(),
        "program_installed" => "program changed".to_owned(),
        other => format!("event: {other}"),
    };
    escape_free(&format!("[{sequence}] {what}"))
}

/// The chatroom's lines.
#[must_use]
pub fn chat_lines(session: &Session) -> Vec<String> {
    if session.events().is_empty() {
        return vec![NO_MESSAGES.to_owned()];
    }
    session
        .events()
        .iter()
        .map(|event| event_line(session, event))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_free_sanitizes_controls_and_bidi_overrides_while_preserving_rtl() {
        assert!(is_escape_free("hello world"));
        assert!(is_escape_free("שלום"));
        assert!(!is_escape_free("hi\x1b[31mred"));
        assert!(!is_escape_free("bidi\u{202E}override"));

        let cleaned = escape_free("a\x1bb\u{202E}c\u{2066}d");
        assert_eq!(cleaned, "a\u{FFFD}bcd");
        assert!(is_escape_free(&cleaned));
        assert_eq!(escape_free("שלום"), "שלום");
    }

    #[test]
    fn panels_helpers_report_counts_and_form_state() {
        let empty = Panels::default();
        assert!(empty.is_empty());
        assert_eq!(empty.total_lines(), 0);
        assert!(!empty.has_active_form());

        let populated = Panels {
            selector: vec!["room/a".to_owned()],
            document: vec!["line 1".to_owned(), "line 2".to_owned()],
            chat: vec!["[1] host: hi".to_owned()],
            form_field_count: 2,
        };
        assert!(!populated.is_empty());
        assert_eq!(populated.total_lines(), 4);
        assert!(populated.has_active_form());
    }

    #[test]
    fn value_text_and_lines_of_format_json_and_multiline_text() {
        assert_eq!(value_text(&serde_json::json!("plain")), "plain");
        assert_eq!(value_text(&serde_json::json!(42)), "42");
        let lines: Vec<String> = lines_of("first\nsecond\x07").collect();
        assert_eq!(lines, vec!["first".to_owned(), "second\u{FFFD}".to_owned()]);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn semantic_table_view_supports_sort_filter_search_and_ascii_fallback() {
        let surface: SemanticSurface = serde_json::from_value(serde_json::json!({
            "version": 1,
            "title": "Leaderboard",
            "root": {
                "kind": "page",
                "children": [
                    {
                        "kind": "table",
                        "attrs": { "title": "Scores" },
                        "children": [
                            {
                                "kind": "row",
                                "children": [
                                    { "kind": "cell", "attrs": { "kind": "header" }, "text": "Player" },
                                    { "kind": "cell", "attrs": { "kind": "header" }, "text": "Score" }
                                ]
                            },
                            {
                                "kind": "row",
                                "children": [
                                    { "kind": "cell", "text": "Charlie" },
                                    { "kind": "cell", "text": "100" }
                                ]
                            },
                            {
                                "kind": "row",
                                "children": [
                                    { "kind": "cell", "text": "Alice" },
                                    { "kind": "cell", "text": "250" }
                                ]
                            },
                            {
                                "kind": "row",
                                "children": [
                                    { "kind": "cell", "text": "Bob" },
                                    { "kind": "cell", "text": "50" }
                                ]
                            }
                        ]
                    }
                ]
            },
            "actions": []
        }))
        .unwrap();

        let mut table = SemanticTableView::from_semantic(&surface).unwrap();
        assert_eq!(table.visible_rows().len(), 3);

        // Sort col 0 ascending (Alice, Bob, Charlie).
        table.cycle_sort();
        assert_eq!(table.visible_rows()[0][0], "Alice");
        assert_eq!(table.visible_rows()[2][0], "Charlie");

        // Sort col 0 descending (Charlie, Bob, Alice).
        table.cycle_sort();
        assert_eq!(table.visible_rows()[0][0], "Charlie");

        // Sort col 1 ascending numerically (50, 100, 250).
        table.cycle_sort();
        assert_eq!(table.visible_rows()[0][1], "50");
        assert_eq!(table.visible_rows()[2][1], "250");

        // Filter + search narrow rows cleanly.
        table.set_filter("li");
        assert_eq!(table.visible_rows().len(), 2); // Alice, Charlie
        table.set_search("250");
        assert_eq!(table.visible_rows().len(), 1);
        assert_eq!(table.visible_rows()[0][0], "Alice");

        let unicode_rendered = table.render_lines(true).join("\n");
        assert!(unicode_rendered.contains('│'));
        assert!(unicode_rendered.contains('▲'));

        let ascii_rendered = table.render_lines(false).join("\n");
        assert!(!ascii_rendered.contains('│'));
        assert!(ascii_rendered.contains('|'));
        assert!(ascii_rendered.contains('^'));

        let lowered_ascii = lower_semantic_terminal(&surface, false).join("\n");
        assert!(lowered_ascii.contains("-----------"));
        assert!(!lowered_ascii.contains('─'));
    }

    #[test]
    fn semantic_table_view_mixed_numeric_text_total_order_and_unicode_filter() {
        let mut table = SemanticTableView {
            title: Some("Mixed".to_owned()),
            headers: vec!["Key".to_owned(), "Name".to_owned()],
            rows: vec![
                vec!["2".to_owned(), "Éclair".to_owned()],
                vec!["10".to_owned(), "Café".to_owned()],
                vec!["1a".to_owned(), "Brioche".to_owned()],
                vec!["2".to_owned(), "Crème".to_owned()],
                vec!["NaN".to_owned(), "Tart".to_owned()],
                vec!["inf".to_owned(), "Flan".to_owned()],
            ],
            sort_col: Some(0),
            sort_asc: true,
            filter_query: String::new(),
            search_query: String::new(),
        };

        // Strict total order: finite numbers first (2, 2, 10), then non-numeric text (1a, inf, NaN).
        let asc: Vec<&str> = table.visible_rows().iter().map(|r| r[0].as_str()).collect();
        assert_eq!(asc, vec!["2", "2", "10", "1a", "inf", "NaN"]);

        table.sort_asc = false;
        let desc: Vec<&str> = table.visible_rows().iter().map(|r| r[0].as_str()).collect();
        assert_eq!(desc, vec!["NaN", "inf", "1a", "10", "2", "2"]);

        // Unicode case-insensitive filter & search.
        table.set_filter("éclair");
        let filtered: Vec<&str> = table.visible_rows().iter().map(|r| r[1].as_str()).collect();
        assert_eq!(filtered, vec!["Éclair"]);

        table.set_filter("");
        table.set_search("CAFÉ");
        let searched: Vec<&str> = table.visible_rows().iter().map(|r| r[1].as_str()).collect();
        assert_eq!(searched, vec!["Café"]);
    }
}

fn compare_table_cells(lhs: &str, rhs: &str) -> std::cmp::Ordering {
    let parse_finite = |s: &str| s.trim().parse::<f64>().ok().filter(|v| v.is_finite());
    match (parse_finite(lhs), parse_finite(rhs)) {
        (Some(l), Some(r)) => l
            .total_cmp(&r)
            .then_with(|| lhs.to_lowercase().cmp(&rhs.to_lowercase()))
            .then_with(|| lhs.cmp(rhs)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => lhs
            .to_lowercase()
            .cmp(&rhs.to_lowercase())
            .then_with(|| lhs.cmp(rhs)),
    }
}
