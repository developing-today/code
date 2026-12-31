//! Multi-platform semantic lowerers for `semantic/1` documents emitted by
//! `Ui.roc` (`WorldSurface::Semantic`).
//!
//! Keeps `id-render` zero-dependency by working on a small, self-contained
//! [`SemanticDoc`] IR (which protocol platforms and `id-core` construct from
//! parsed JSON). Covers all 39 portable `semantic/1` element kinds with
//! explicit, escape-safe lowering arms across four native targets from ONE
//! pure Roc app:
//!
//! 1. **Native HTML5 (`lower_semantic_html`)** — zero WASM, zero terminal
//!    emulator, ARIA landmarks, `<form>`/`<input>`/`<button>`/`<dialog>`/
//!    `<details>` controls, and `<embed-slot kind="wasm">` lowering to
//!    `<roc-wasm-app>` paired with a mandatory `<noscript>` semantic fallback.
//! 2. **Terminal TUI / Plain Text (`lower_semantic_terminal`)** — box-drawn
//!    panels, numbered links `[1]`..`[9]`, inline form/preference prompts with
//!    masked secrets, and an escape-free plain-text mode (`ansi = false`, zero
//!    `0x1B`/`U+009B` bytes and zero CSI/OSC parameter residue).
//! 3. **RFC 1436 Gopher (`lower_semantic_gopher`)** — canonical Gopher menu
//!    lines (`i`, `0`, `1`, `7`, `h`, `I`, `g`) terminated with `.\r\n`.
//! 4. **Gemini (`lower_semantic_gemini`)** — `text/gemini` Gemtext headings,
//!    lists, quotes, fenced preformatted blocks, links (`=>`), and structured
//!    `10`/`11` input prompt routes with anti-smuggling sanitization.

mod protocols;

use std::collections::BTreeMap;
use std::fmt::Write as _;

mod composite;
mod composite_line;

/// One action declared on a [`SemanticDoc`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticDocAction {
    /// Action identifier.
    pub id: String,
    /// Action verb or payload.
    pub action: String,
    /// Human-readable label.
    pub label: String,
}

/// One node in a target-neutral `semantic/1` tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SemanticDocNode {
    /// Plain inline text.
    Text(String),
    /// Structured element (`kind`, stringified `attrs`, optional leaf `text`, `children`).
    Element {
        /// Element tag name (`page`, `section`, `heading`, `link`, `form`, `embed-slot`, ...).
        kind: String,
        /// Element attributes.
        attrs: BTreeMap<String, String>,
        /// Optional direct text payload.
        text: Option<String>,
        /// Child nodes.
        children: Vec<Self>,
    },
}

/// Target-neutral `semantic/1` document consumed by all four multi-platform
/// lowerers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticDoc {
    /// Document title.
    pub title: String,
    /// Root semantic node.
    pub root: SemanticDocNode,
    /// Top-level actions.
    pub actions: Vec<SemanticDocAction>,
}

/// Options for [`lower_semantic_html`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HtmlLowerOptions {
    /// Base route prefix for form actions and relative links (e.g., `/native/chess`).
    pub action_route: String,
    /// Whether to wrap in a full `<!doctype html>` shell (`true`) or fragment (`false`).
    pub full_document: bool,
    /// Optional script URL for `<roc-wasm-app>` ONLY when the document actually
    /// contains an `<embed-slot kind="wasm">`. Never emitted for pure zero-WASM pages.
    pub wasm_embed_script: Option<String>,
}

impl Default for HtmlLowerOptions {
    fn default() -> Self {
        Self {
            action_route: "/".to_owned(),
            full_document: true,
            wasm_embed_script: Some("/static/roc-web-wasm/embed.mjs".to_owned()),
        }
    }
}

/// Options for [`lower_semantic_terminal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalLowerOptions {
    /// Target viewport width in columns.
    pub width: usize,
    /// When `false`, emits zero ANSI escape bytes (`0x1B`) for line/text mode.
    pub ansi: bool,
}

impl Default for TerminalLowerOptions {
    fn default() -> Self {
        Self {
            width: 80,
            ansi: true,
        }
    }
}

/// Result of lowering a [`SemanticDoc`] for terminal presentation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalLowerOutput {
    /// Rendered terminal or plain-text lines joined by `\n`.
    pub text: String,
    /// Extracted numbered link targets (`1`-based index → target URI/action).
    pub links: Vec<(usize, String)>,
}

/// Options for [`lower_semantic_gopher`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GopherLowerOptions {
    /// Hostname emitted in RFC 1436 menu lines.
    pub host: String,
    /// TCP port emitted in RFC 1436 menu lines.
    pub port: u16,
    /// Base selector prefix (e.g., `/apps/qotd`).
    pub base_selector: String,
}

impl Default for GopherLowerOptions {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_owned(),
            port: 70,
            base_selector: String::new(),
        }
    }
}

/// Result of lowering a [`SemanticDoc`] for Gemini (`text/gemini`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeminiLowerOutput {
    /// Gemtext body (`20 text/gemini`).
    pub body: String,
    /// Extracted input prompts (`(route, prompt_label, sensitive)` for Gemini `10`/`11`).
    pub input_prompts: Vec<(String, String, bool)>,
}

// ---------------------------------------------------------------------------
// Shared zero-dependency sanitization & attribute helpers
// ---------------------------------------------------------------------------

fn attr<'a>(attrs: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    attrs.get(key).map(String::as_str)
}

fn attr_or<'a>(attrs: &'a BTreeMap<String, String>, key: &str, default: &'a str) -> &'a str {
    attrs.get(key).map_or(default, String::as_str)
}

fn attr_non_empty<'a>(attrs: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    attr(attrs, key).filter(|s| !s.trim().is_empty())
}

// UAX #9 embedding, override and isolate controls are format characters,
// not is_control(). Strip these from authored display text without
// removing ordinary characters in right-to-left scripts.
pub(crate) const fn is_directional_formatting(ch: char) -> bool {
    matches!(ch, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// A name made only of whitespace, controls, or directional
/// formatting renders empty once `escape_html` strips those
/// characters, so it is no accessible name at all (#22028) even
/// though a plain `trim()` check passes it.
fn has_visible_text(s: &str) -> bool {
    s.chars()
        .any(|c| !c.is_whitespace() && !c.is_control() && !is_directional_formatting(c))
}

fn escape_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if is_directional_formatting(c) => {}
            c if c.is_control() && c != '\n' && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

fn escape_html_attr(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\n' | '\r' | '\t' => out.push(' '),
            c if is_directional_formatting(c) => {}
            c if c.is_control() || c == '\u{2028}' || c == '\u{2029}' => {}
            c => out.push(c),
        }
    }
    out
}

fn sanitize_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|c| c.is_control() || c == '\u{2028}' || c == '\u{2029}')
    {
        return None;
    }
    if trimmed.starts_with("//") || trimmed.starts_with("/\\") || trimmed.starts_with('\\') {
        return None;
    }
    if trimmed.starts_with('/') || trimmed.starts_with('#') || trimmed.starts_with('?') {
        return Some(trimmed.to_owned());
    }
    if let Some((scheme, _)) = trimmed.split_once(':') {
        let lower = scheme.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "http" | "https" | "id" | "gopher" | "gemini" | "mailto" | "ssh" | "telnet"
        ) {
            return Some(trimmed.to_owned());
        }
        return None;
    }
    Some(trimmed.to_owned())
}

#[derive(Clone, Copy)]
enum AnsiState {
    Normal,
    Esc,
    EscIntermediate,
    Csi,
    Osc,
    StringSeq,
    StringEsc,
}

fn strip_ansi_impl(s: &str, single_line: bool) -> String {
    let mut out = String::with_capacity(s.len());
    let mut state = AnsiState::Normal;
    let mut chars = s.chars().peekable();

    while let Some(ch) = chars.next() {
        match state {
            AnsiState::Normal => match ch {
                '\x1b' => state = AnsiState::Esc,
                '\u{009b}' => state = AnsiState::Csi,
                '\u{009d}' => state = AnsiState::Osc,
                '\u{0090}' | '\u{0098}' | '\u{009e}' | '\u{009f}' => state = AnsiState::StringSeq,
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        let _ = chars.next();
                    }
                    if single_line {
                        out.push(' ');
                    }
                }
                '\n' => {
                    if single_line {
                        out.push(' ');
                    }
                }
                '\t' => out.push_str(if single_line { " " } else { "    " }),
                c if c.is_control() || c == '\u{2028}' || c == '\u{2029}' => {}
                c => out.push(c),
            },
            AnsiState::Esc => match ch {
                '[' => state = AnsiState::Csi,
                ']' => state = AnsiState::Osc,
                'P' | 'X' | '^' | '_' => state = AnsiState::StringSeq,
                '\x1b' => state = AnsiState::Esc,
                '\x20'..='\x2f' => state = AnsiState::EscIntermediate,
                _ => state = AnsiState::Normal,
            },
            AnsiState::EscIntermediate => match ch {
                '\x20'..='\x2f' => {}
                '\x1b' => state = AnsiState::Esc,
                _ => state = AnsiState::Normal,
            },
            AnsiState::Csi => match ch {
                '\x20'..='\x3f' => {}
                '\x1b' => state = AnsiState::Esc,
                '\u{009b}' => state = AnsiState::Csi,
                '\u{009d}' => state = AnsiState::Osc,
                _ => state = AnsiState::Normal,
            },
            AnsiState::Osc => match ch {
                '\x07' | '\u{009c}' => state = AnsiState::Normal,
                '\x1b' => state = AnsiState::StringEsc,
                _ => {}
            },
            AnsiState::StringSeq => match ch {
                '\u{009c}' => state = AnsiState::Normal,
                '\x1b' => state = AnsiState::StringEsc,
                _ => {}
            },
            AnsiState::StringEsc => match ch {
                '[' => state = AnsiState::Csi,
                ']' => state = AnsiState::Osc,
                'P' | 'X' | '^' | '_' => state = AnsiState::StringSeq,
                '\x1b' => state = AnsiState::Esc,
                '\x20'..='\x2f' => state = AnsiState::EscIntermediate,
                _ => state = AnsiState::Normal,
            },
        }
    }

    out
}

fn strip_ansi_and_ctrl(s: &str) -> String {
    strip_ansi_impl(s, true)
}

fn strip_ansi_and_ctrl_line(line: &str) -> String {
    strip_ansi_impl(line, false)
}

fn sanitize_gopher_field(s: &str) -> String {
    // Remove field separators before the single-line sanitizer expands tabs.
    strip_ansi_and_ctrl(&s.replace('\t', ""))
        .chars()
        .filter(|&c| !c.is_control() && c != '\t' && c != '\r' && c != '\n')
        .collect()
}

fn sanitize_route_segment(s: &str) -> String {
    let clean = strip_ansi_and_ctrl(s);
    let trimmed = clean.trim();
    let mut out = String::with_capacity(trimmed.len());
    for ch in trimmed.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | ':') {
            out.push(ch);
        } else if ch.is_whitespace() || matches!(ch, '/' | '?' | '#' | '\\') {
            out.push('-');
        }
    }
    while out.contains("..") {
        out = out.replace("..", "-");
    }
    let trimmed_edges = out.trim_matches(|c| c == '-' || c == '.');
    if trimmed_edges.is_empty() {
        "item".to_owned()
    } else {
        trimmed_edges.to_owned()
    }
}

fn encode_gemini_url_chars(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            c if c.is_whitespace() => out.push_str("%20"),
            '>' => out.push_str("%3E"),
            '<' => out.push_str("%3C"),
            c if c.is_control() || c == '\u{2028}' || c == '\u{2029}' => {}
            c => out.push(c),
        }
    }
    out
}

fn sanitize_gemini_url(raw: &str) -> Option<String> {
    let safe = sanitize_url(raw)?;
    let encoded = encode_gemini_url_chars(&safe);
    (!encoded.is_empty()).then_some(encoded)
}

fn sanitize_gemini_base_route(raw: &str) -> String {
    let clean = strip_ansi_and_ctrl(raw);
    encode_gemini_url_chars(clean.trim().trim_end_matches('/'))
}

fn sanitize_gemtext_plain_line(s: &str) -> String {
    let clean = strip_ansi_and_ctrl(s);
    let trimmed = clean.trim_start();
    if trimmed.starts_with("=>")
        || trimmed.starts_with("```")
        || trimmed.starts_with('#')
        || trimmed.starts_with("* ")
        || trimmed.starts_with('>')
    {
        format!("\\{clean}")
    } else {
        clean
    }
}

fn sanitize_gemtext_pre_line(line: &str) -> String {
    let clean = strip_ansi_and_ctrl_line(line);
    if clean.trim_start().starts_with("```") {
        format!("\\{clean}")
    } else {
        clean
    }
}

fn is_truthy(val: Option<&str>) -> bool {
    val.is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "true" | "1" | "yes" | "on"
        )
    })
}

fn is_explicitly_false(val: Option<&str>) -> bool {
    val.is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "false" | "0" | "no" | "off"
        )
    })
}

/// Interactive capabilities declared on a semantic `table` element.
///
/// Apps declare these capabilities semantically instead of importing JS sort /
/// resize libraries directly. Zero-JS targets deterministically apply
/// `default_sort` at lowering time, HTML emits `data-table-caps` /
/// `data-default-sort` hooks so the repo-published enhancer attaches
/// automatically, and native platforms map the same flags to native controls.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableCaps {
    /// Column sorting requested (`sortable` or `resizeableSortedTable`).
    pub sortable: bool,
    /// Column resizing requested (`resizable` or `resizeableSortedTable`).
    pub resizable: bool,
    /// Row filtering requested (`filterable`).
    pub filterable: bool,
    /// Substring/full-text search requested (`searchable`).
    pub searchable: bool,
    /// Deterministic default sort spec (`"<col-or-index>:<asc|desc>"`).
    pub default_sort: Option<String>,
}

impl TableCaps {
    /// Returns `true` if any interactive table capability is requested.
    #[must_use]
    pub const fn any(&self) -> bool {
        self.sortable || self.resizable || self.filterable || self.searchable
    }

    /// Space-separated capability tokens for `data-table-caps`.
    #[must_use]
    pub fn caps_list(&self) -> String {
        let mut caps = Vec::new();
        if self.sortable {
            caps.push("sortable");
        }
        if self.resizable {
            caps.push("resizable");
        }
        if self.filterable {
            caps.push("filterable");
        }
        if self.searchable {
            caps.push("searchable");
        }
        caps.join(" ")
    }
}

/// Parse semantic table capability attributes, including the
/// `resizeableSortedTable` shorthand alias.
#[must_use]
pub fn parse_table_caps(attrs: &BTreeMap<String, String>) -> TableCaps {
    let combo = is_truthy(attrs.get("resizeableSortedTable").map(String::as_str))
        || is_truthy(attrs.get("resizableSortedTable").map(String::as_str))
        || attrs
            .get("kind")
            .is_some_and(|k| k == "resizeableSortedTable" || k == "resizableSortedTable");
    TableCaps {
        sortable: combo || is_truthy(attrs.get("sortable").map(String::as_str)),
        resizable: combo || is_truthy(attrs.get("resizable").map(String::as_str)),
        filterable: is_truthy(attrs.get("filterable").map(String::as_str)),
        searchable: is_truthy(attrs.get("searchable").map(String::as_str)),
        default_sort: attr_non_empty(attrs, "default-sort")
            .or_else(|| attr_non_empty(attrs, "default_sort"))
            .map(ToOwned::to_owned),
    }
}

fn is_header_row(node: &SemanticDocNode) -> bool {
    let SemanticDocNode::Element { kind, children, .. } = node else {
        return false;
    };
    if kind != "row" {
        return false;
    }
    children.iter().any(|c| {
        matches!(
            c,
            SemanticDocNode::Element { kind, attrs, .. }
                if kind == "cell" && attrs.get("kind").map(String::as_str) == Some("header")
        )
    })
}

fn row_cell_text(node: &SemanticDocNode, col_idx: usize) -> String {
    let SemanticDocNode::Element { children, .. } = node else {
        return String::new();
    };
    let Some(cell) = children
        .iter()
        .filter(|c| matches!(c, SemanticDocNode::Element { kind, .. } if kind == "cell"))
        .nth(col_idx)
    else {
        return String::new();
    };
    let mut s = String::new();
    flatten_text(cell, &mut s);
    s.trim().to_owned()
}

fn resolve_sort_spec(children: &[SemanticDocNode], spec: &str) -> Option<(usize, bool)> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (col_token, dir_token) = match trimmed.rsplit_once(':') {
        Some((c, d)) => (c.trim(), d.trim()),
        None => (trimmed, "asc"),
    };
    let desc = dir_token.eq_ignore_ascii_case("desc");
    if let Ok(idx) = col_token.parse::<usize>() {
        return Some((idx, desc));
    }
    // Match against header cell text (case-insensitive).
    for row in children.iter().filter(|c| is_header_row(c)) {
        if let SemanticDocNode::Element { children: cells, .. } = row {
            for (idx, cell) in cells
                .iter()
                .filter(|c| matches!(c, SemanticDocNode::Element { kind, .. } if kind == "cell"))
                .enumerate()
            {
                let mut text = String::new();
                flatten_text(cell, &mut text);
                if text.trim().eq_ignore_ascii_case(col_token) {
                    return Some((idx, desc));
                }
            }
        }
    }
    None
}

/// Deterministically order a table's children according to `default_sort`.
///
/// Header rows stay at the top in original order; body rows are stably sorted
/// by the selected column (numeric-aware when both values parse as finite
/// floats, otherwise case-insensitive lexicographic order).
#[must_use]
pub fn sort_table_rows<'a>(
    children: &'a [SemanticDocNode],
    default_sort: Option<&str>,
) -> Vec<&'a SemanticDocNode> {
    let Some((col_idx, desc)) = default_sort.and_then(|s| resolve_sort_spec(children, s)) else {
        return children.iter().collect();
    };
    let mut header_rows = Vec::new();
    let mut body_rows = Vec::new();
    let mut other_nodes = Vec::new();
    for child in children {
        if is_header_row(child) {
            header_rows.push(child);
        } else if matches!(child, SemanticDocNode::Element { kind, .. } if kind == "row") {
            body_rows.push(child);
        } else {
            other_nodes.push(child);
        }
    }
    body_rows.sort_by(|a, b| {
        let av = row_cell_text(a, col_idx);
        let bv = row_cell_text(b, col_idx);
        let ord = match (av.parse::<f64>(), bv.parse::<f64>()) {
            (Ok(an), Ok(bn)) if an.is_finite() && bn.is_finite() => an
                .partial_cmp(&bn)
                .unwrap_or(std::cmp::Ordering::Equal),
            _ => av.to_ascii_lowercase().cmp(&bv.to_ascii_lowercase()),
        };
        if desc { ord.reverse() } else { ord }
    });
    let mut out = Vec::with_capacity(children.len());
    out.extend(other_nodes);
    out.extend(header_rows);
    out.extend(body_rows);
    out
}

fn parse_opacity_attr(attrs: &BTreeMap<String, String>) -> f64 {
    attrs
        .get("opacity")
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .map_or(0.6, |v| v.clamp(0.0, 1.0))
}

fn safe_id_slug(raw: &str, default: &str) -> String {
    let slug: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    if slug.is_empty() {
        default.to_owned()
    } else {
        slug
    }
}

fn resolve_menu_item_label<'a>(
    attrs: &'a BTreeMap<String, String>,
    text: Option<&'a str>,
) -> &'a str {
    text.filter(|s| !s.trim().is_empty())
        .or_else(|| attr_non_empty(attrs, "label"))
        .or_else(|| attr_non_empty(attrs, "title"))
        .or_else(|| attr_non_empty(attrs, "action"))
        .unwrap_or("Item")
}

fn resolve_tab_label<'a>(attrs: &'a BTreeMap<String, String>, text: Option<&'a str>) -> &'a str {
    attr_non_empty(attrs, "label")
        .or_else(|| attr_non_empty(attrs, "title"))
        .or_else(|| text.filter(|s| !s.trim().is_empty()))
        .unwrap_or("Tab")
}

fn is_tab_active(attrs: &BTreeMap<String, String>) -> bool {
    is_truthy(attr(attrs, "active").or_else(|| attr(attrs, "selected")))
}

fn is_dialog_open(attrs: &BTreeMap<String, String>) -> bool {
    !is_explicitly_false(attr(attrs, "open"))
}

fn resolve_pref_meta(attrs: &BTreeMap<String, String>) -> (&str, &str, &str, &str) {
    let name = attr(attrs, "name")
        .or_else(|| attr(attrs, "bind"))
        .or_else(|| attr(attrs, "id"))
        .unwrap_or("preference");
    let label = attr_or(attrs, "label", name);
    let pref_kind = attr_or(attrs, "kind", "text");
    let value = attr_or(attrs, "value", "");
    (name, label, pref_kind, value)
}

fn has_interactive_child(children: &[SemanticDocNode]) -> bool {
    children.iter().any(|child| match child {
        SemanticDocNode::Text(_) => false,
        SemanticDocNode::Element { kind, children, .. } => {
            matches!(
                kind.as_str(),
                "link" | "button" | "menu-item" | "field" | "preference" | "form" | "embed-slot"
            ) || has_interactive_child(children)
        }
    })
}

fn contains_wasm_embed(node: &SemanticDocNode) -> bool {
    match node {
        SemanticDocNode::Text(_) => false,
        SemanticDocNode::Element {
            kind,
            attrs,
            children,
            ..
        } => {
            (kind == "embed-slot"
                && attr(attrs, "kind").is_some_and(|k| k.eq_ignore_ascii_case("wasm")))
                || children.iter().any(contains_wasm_embed)
        }
    }
}

fn flatten_text(node: &SemanticDocNode, out: &mut String) {
    match node {
        SemanticDocNode::Text(s) => out.push_str(&strip_ansi_and_ctrl(s)),
        SemanticDocNode::Element { text, children, .. } => {
            if let Some(t) = text {
                out.push_str(&strip_ansi_and_ctrl(t));
            }
            for child in children {
                flatten_text(child, out);
            }
        }
    }
}

fn flatten_raw_multiline(node: &SemanticDocNode, out: &mut String) {
    match node {
        SemanticDocNode::Text(s) => out.push_str(s),
        SemanticDocNode::Element { text, children, .. } => {
            if let Some(t) = text {
                out.push_str(t);
            }
            for child in children {
                flatten_raw_multiline(child, out);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 1. Native HTML5 + ARIA lowerer
// ---------------------------------------------------------------------------

// Language metadata is explicit. This is a conservative shape check for
// language tags, not a locale registry or language inference system.
fn document_html_metadata(root: &SemanticDocNode) -> (&str, &'static str) {
    let SemanticDocNode::Element { attrs, .. } = root else {
        return ("en", "");
    };
    let valid_language = |value: &str| {
        if value.len() > 63 {
            return false;
        }
        let mut subtags = value.split('-');
        subtags.next().is_some_and(|first| {
            (1..=8).contains(&first.len()) && first.bytes().all(|byte| byte.is_ascii_alphabetic())
        }) && subtags.all(|part| {
            (1..=8).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
    };
    let language = attrs
        .get("lang")
        .map(String::as_str)
        .filter(|value| valid_language(value))
        .unwrap_or("en");
    let direction = match attrs.get("dir").map(String::as_str) {
        Some("ltr") => " dir=\"ltr\"",
        Some("rtl") => " dir=\"rtl\"",
        Some("auto") => " dir=\"auto\"",
        _ => "",
    };
    (language, direction)
}

/// Per-document state used only by native HTML lowering.
struct HtmlLowerContext<'a> {
    options: &'a HtmlLowerOptions,
    tab_groups: BTreeMap<String, usize>,
}

impl<'a> HtmlLowerContext<'a> {
    fn new(options: &'a HtmlLowerOptions) -> Self {
        Self {
            options,
            tab_groups: BTreeMap::new(),
        }
    }

    fn tab_anchor_base(&mut self, slug: String) -> String {
        let count = self.tab_groups.entry(slug.clone()).or_default();
        *count += 1;
        if *count == 1 {
            format!("id-tabs-{slug}")
        } else {
            // A separate prefix cannot collide with a user title's legacy
            // id-tabs-* group, even if that title contains numeric suffixes.
            format!("id-tab-group-{slug}-{count}")
        }
    }
}

/// Lower a [`SemanticDoc`] into native semantic HTML5 + ARIA **without WASM**
/// and **without any terminal emulator**.
///
/// Only when the document explicitly contains `<embed-slot kind="wasm">` does
/// the output emit a `<roc-wasm-app>` custom element paired with a mandatory
/// `<noscript>` semantic fallback.
#[must_use]
pub fn lower_semantic_html(doc: &SemanticDoc, opts: &HtmlLowerOptions) -> String {
    let mut body = String::new();
    lower_html_node(&doc.root, &mut HtmlLowerContext::new(opts), &mut body);
    if !doc.actions.is_empty() {
        body.push_str("<nav class=\"id-actions\" aria-label=\"Actions\">");
        for act in &doc.actions {
            // An empty/whitespace/control-only label would leave the
            // action button nameless (WCAG 4.1.2, #22028): fall back to
            // the action verb, then the id, then a generic name.
            let label = [&act.label, &act.action, &act.id]
                .into_iter()
                .find(|s| has_visible_text(s))
                .map_or("Action", String::as_str);
            let _ = write!(
                body,
                "<form method=\"post\" action=\"{}\" class=\"id-action-form\">\
                 <button type=\"submit\" name=\"action\" value=\"{}\">{}</button></form>",
                escape_html(&opts.action_route),
                escape_html(&act.action),
                escape_html(label),
            );
        }
        body.push_str("</nav>");
    }

    if !opts.full_document {
        return body;
    }

    let (language, direction) = document_html_metadata(&doc.root);
    let has_wasm = contains_wasm_embed(&doc.root);
    let embed_script = if has_wasm {
        opts.wasm_embed_script
            .as_deref()
            .and_then(sanitize_url)
            .map(|src| {
                format!(
                    "<script type=\"module\" src=\"{}\"></script>",
                    escape_html_attr(&src)
                )
            })
            .unwrap_or_default()
    } else {
        String::new()
    };

    format!(
        "<!doctype html>\n<html lang=\"{language}\"{direction}>\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n\
         <title>{}</title>\n\
         <style>body{{font-family:system-ui,sans-serif;background:#0d1117;color:#e6edf3;margin:0;padding:1rem}}\
         .id-split{{display:flex;gap:1rem;flex-wrap:wrap}}.id-split[data-direction=v]{{flex-direction:column}}.id-panel,.id-card{{border:1px solid #30363d;border-radius:8px;padding:0.75rem;background:#161b22}}\
         .id-status-bar{{border-top:1px solid #30363d;padding:0.5rem;font-family:monospace;font-size:0.85rem}}\
         .id-toolbar,.id-tabs{{display:flex;gap:0.5rem;flex-wrap:wrap}}\
         dialog.id-dialog{{background:#161b22;color:#e6edf3;border:1px solid #58a6ff;border-radius:8px;padding:1rem}}\
         a{{color:#58a6ff}}button{{background:#21262d;color:#e6edf3;border:1px solid #30363d;border-radius:6px;padding:0.35rem 0.7rem;cursor:pointer}}\
         a:focus-visible,button:focus-visible,input:focus-visible,select:focus-visible,textarea:focus-visible,summary:focus-visible,[tabindex]:focus-visible{{outline:3px solid #58a6ff;outline-offset:3px}}\
         button,input,select,textarea,summary{{min-inline-size:24px;min-block-size:24px}}\
         @media (forced-colors:active){{:focus-visible{{outline-color:Highlight}}button{{border-color:ButtonText}}}}\
         @media (prefers-reduced-motion:reduce){{html{{scroll-behavior:auto}}main[data-id-surface],main[data-id-surface] *{{animation:none;transition:none;scroll-behavior:auto}}}}\
         .id-skip-link{{position:absolute;left:-9999px;top:auto;width:1px;height:1px;overflow:hidden}}.id-skip-link:focus-visible{{position:static;width:auto;height:auto;overflow:visible}}\
         table{{border-collapse:collapse;width:100%}}td,th{{border:1px solid #30363d;padding:0.35rem 0.5rem}}</style>\n\
         </head>\n<body>\n<a class=\"id-skip-link\" href=\"#id-main\">Skip to main content</a>\n<main id=\"id-main\" tabindex=\"-1\" data-id-surface=\"semantic-native\">\n{}\n</main>\n{}\n</body>\n</html>\n",
        escape_html(&doc.title),
        body,
        embed_script,
    )
}

fn lower_html_body(
    text: Option<&str>,
    children: &[SemanticDocNode],
    opts: &mut HtmlLowerContext<'_>,
    out: &mut String,
) {
    if let Some(t) = text {
        out.push_str(&escape_html(t));
    }
    for child in children {
        lower_html_node(child, opts, out);
    }
}

fn write_html_wrapped(
    tag: &str,
    open_attrs: &str,
    text: Option<&str>,
    children: &[SemanticDocNode],
    opts: &mut HtmlLowerContext<'_>,
    out: &mut String,
) {
    let _ = write!(out, "<{tag}{open_attrs}>");
    lower_html_body(text, children, opts, out);
    let _ = write!(out, "</{tag}>");
}

fn write_html_titled_region(
    tag: &str,
    cls: &str,
    role: Option<&str>,
    default_label: Option<&str>,
    heading_tag: &str,
    attrs: &BTreeMap<String, String>,
    text: Option<&str>,
    children: &[SemanticDocNode],
    opts: &mut HtmlLowerContext<'_>,
    out: &mut String,
) {
    let title = attr_non_empty(attrs, "title");
    let _ = write!(out, "<{tag} class=\"{cls}\"");
    if let Some(r) = role {
        let _ = write!(out, " role=\"{r}\"");
    }
    if let Some(label) = title.or(default_label) {
        let _ = write!(out, " aria-label=\"{}\"", escape_html_attr(label));
    }
    out.push('>');
    if let Some(t) = title {
        let _ = write!(out, "<{heading_tag}>{}</{heading_tag}>", escape_html(t));
    }
    lower_html_body(text, children, opts, out);
    let _ = write!(out, "</{tag}>");
}

fn lower_html_node(node: &SemanticDocNode, opts: &mut HtmlLowerContext<'_>, out: &mut String) {
    match node {
        SemanticDocNode::Text(s) => out.push_str(&escape_html(s)),
        SemanticDocNode::Element {
            kind,
            attrs,
            text,
            children,
        } => match kind.as_str() {
            "document" => {
                out.push_str("<div class=\"id-document\" role=\"document\"");
                if let Some(v) = attr_non_empty(attrs, "version") {
                    let _ = write!(out, " data-version=\"{}\"", escape_html_attr(v));
                }
                out.push('>');
                lower_html_body(text.as_deref(), children, opts, out);
                out.push_str("</div>");
            }
            "page" => write_html_titled_region(
                "section",
                "id-page",
                None,
                None,
                "h2",
                attrs,
                text.as_deref(),
                children,
                opts,
                out,
            ),
            "section" => write_html_titled_region(
                "section",
                "id-section",
                None,
                None,
                "h2",
                attrs,
                text.as_deref(),
                children,
                opts,
                out,
            ),
            "settings" => write_html_titled_region(
                "section",
                "id-settings",
                Some("region"),
                Some("Settings"),
                "h2",
                attrs,
                text.as_deref(),
                children,
                opts,
                out,
            ),
            "panel" | "card" => {
                let cls = if kind == "card" {
                    "id-card"
                } else {
                    "id-panel"
                };
                let _ = write!(out, "<section class=\"{cls}\">");
                if let Some(title) = attr(attrs, "title") {
                    let _ = write!(out, "<h3>{}</h3>", escape_html(title));
                }
                lower_html_body(text.as_deref(), children, opts, out);
                out.push_str("</section>");
            }
            "heading" => {
                let lvl = attr(attrs, "level")
                    .and_then(|v| v.parse::<u8>().ok())
                    .unwrap_or(2)
                    .clamp(1, 6);
                let tag = format!("h{lvl}");
                write_html_wrapped(&tag, "", text.as_deref(), children, opts, out);
            }
            "link" => {
                let href = attr(attrs, "to")
                    .or_else(|| attr(attrs, "href"))
                    .and_then(sanitize_url)
                    .unwrap_or_else(|| "#".to_owned());
                // Blank text children cannot name a link (#22028). Preserve
                // names supplied by element children, such as an image's alt.
                let named = text.as_deref().is_some_and(has_visible_text)
                    || children.iter().any(|child| match child {
                        SemanticDocNode::Text(s) => has_visible_text(s),
                        SemanticDocNode::Element { .. } => true,
                    });
                if named {
                    let _ = write!(out, "<a href=\"{}\">", escape_html(&href));
                } else {
                    // A whitespace-only title must not shadow a real
                    // label: filter each candidate, not just the first.
                    let name = ["title", "label"]
                        .iter()
                        .find_map(|key| {
                            attrs
                                .get(*key)
                                .map(String::as_str)
                                .filter(|t| has_visible_text(t))
                        })
                        .unwrap_or(&href);
                    let _ = write!(
                        out,
                        "<a href=\"{}\" aria-label=\"{}\">",
                        escape_html(&href),
                        escape_html(name)
                    );
                }
                if let Some(t) = text {
                    out.push_str(&escape_html(t));
                }
                for child in children {
                    lower_html_node(child, opts, out);
                }
                out.push_str("</a>");
            }
            "form" => {
                let (action, logical_action) = match attr(attrs, "action") {
                    Some(u)
                        if u.starts_with('/')
                            || u.starts_with("http://")
                            || u.starts_with("https://") =>
                    {
                        (
                            sanitize_url(u).unwrap_or_else(|| opts.options.action_route.clone()),
                            None,
                        )
                    }
                    Some(u) if u.contains(':') && sanitize_url(u).is_none() => {
                        (opts.options.action_route.clone(), None)
                    }
                    Some(logical) if !logical.is_empty() => {
                        (opts.options.action_route.clone(), Some(logical))
                    }
                    _ => (opts.options.action_route.clone(), None),
                };
                let open = logical_action.map_or_else(
                    || format!(" method=\"post\" action=\"{}\"", escape_html_attr(&action)),
                    |logical| {
                        format!(
                            " method=\"post\" action=\"{}\" data-action=\"{}\"",
                            escape_html_attr(&action),
                            escape_html_attr(logical)
                        )
                    },
                );
                write_html_wrapped("form", &open, None, children, opts, out);
            }
            "field" => {
                // #22028: a whitespace-only name/label is no accessible
                // name (WCAG 4.1.2); fall through like a missing one.
                // Likewise a whitespace-only name must not shadow a
                // real id.
                let name = ["name", "id"]
                    .iter()
                    .find_map(|key| {
                        attrs
                            .get(*key)
                            .map(String::as_str)
                            .filter(|t| has_visible_text(t))
                    })
                    .unwrap_or("input");
                let label = attrs
                    .get("label")
                    .map(String::as_str)
                    .filter(|t| has_visible_text(t))
                    .unwrap_or(name);
                let input_type = match attrs.get("kind").map(String::as_str) {
                    Some("secret" | "password") => "password",
                    Some("number") => "number",
                    Some("date") => "date",
                    Some("checkbox") => "checkbox",
                    Some("file") => "file",
                    _ => "text",
                };
                let value = attr_or(attrs, "value", "");
                let field_id = format!("id-field-{}", safe_id_slug(name, "input"));
                let _ = write!(
                    out,
                    "<label for=\"{id}\">{lbl}: </label><input id=\"{id}\" type=\"{input_type}\" name=\"{n}\" value=\"{v}\" aria-label=\"{la}\">",
                    id = escape_html_attr(&field_id),
                    lbl = escape_html(label),
                    n = escape_html_attr(name),
                    v = escape_html_attr(value),
                    la = escape_html_attr(label),
                );
            }
            "button" => {
                // #22028: a whitespace-only label is no accessible name
                // (WCAG 4.1.2); fall through to the default.
                let label = text
                    .as_deref()
                    .filter(|t| has_visible_text(t))
                    .or_else(|| {
                        attrs
                            .get("label")
                            .map(String::as_str)
                            .filter(|t| has_visible_text(t))
                    })
                    .unwrap_or("Submit");
                let action = attr_or(attrs, "action", "");
                if action.is_empty() {
                    let _ = write!(
                        out,
                        "<button type=\"submit\">{}</button>",
                        escape_html(label)
                    );
                } else {
                    let _ = write!(
                        out,
                        "<button type=\"submit\" name=\"action\" value=\"{}\">{}</button>",
                        escape_html_attr(action),
                        escape_html(label),
                    );
                }
            }
            "embed-slot" => {
                let embed_kind = attrs.get("kind").map(String::as_str).unwrap_or("app");
                // A control/BiDi-only app id or fallback renders
                // empty once escape_html strips it: fall back like
                // every other accessible name (#22028), never emit
                // an empty aria-label or blank fallback text.
                let app_id = attrs
                    .get("app")
                    .map(String::as_str)
                    .filter(|a| has_visible_text(a))
                    .unwrap_or("unknown");
                let slot = attrs.get("slot").map(String::as_str).unwrap_or("slot");
                let mode = attrs.get("mode").map(String::as_str).unwrap_or("embed");
                let src = attrs
                    .get("src")
                    .and_then(|s| sanitize_url(s))
                    .unwrap_or_else(|| format!("/apps/{app_id}/{app_id}-web.wasm"));
                let fallback = attrs
                    .get("fallback")
                    .map(String::as_str)
                    .filter(|f| has_visible_text(f))
                    .unwrap_or("Interactive app");
                if embed_kind.eq_ignore_ascii_case("wasm")
                    && opts.options.wasm_embed_script.is_some()
                {
                    let _ = write!(
                        out,
                        "<roc-wasm-app data-app=\"{a}\" data-slot=\"{s}\" data-mode=\"{m}\" src=\"{u}\">\
                         <noscript><div class=\"id-embed-fallback\" role=\"region\" aria-label=\"{a}\">{fb}</div></noscript>\
                         </roc-wasm-app>",
                        a = escape_html_attr(app_id),
                        s = escape_html_attr(slot),
                        m = escape_html_attr(mode),
                        u = escape_html_attr(&src),
                        fb = escape_html(fallback),
                    );
                } else {
                    let _ = write!(
                        out,
                        "<section class=\"id-embed-slot\" data-app=\"{}\" data-slot=\"{}\" data-mode=\"{}\">{}</section>",
                        escape_html_attr(app_id),
                        escape_html_attr(slot),
                        escape_html_attr(mode),
                        escape_html(fallback),
                    );
                }
            }
            "image" => {
                // WCAG 2.2 AA (#22028): a decorative image is hidden from
                // assistive tech with empty alt; a missing alt is also
                // empty rather than the useless literal "image", which
                // screen readers would announce for every such image.
                let decorative = attrs
                    .get("decorative")
                    .is_some_and(|v| v.eq_ignore_ascii_case("true"));
                let alt = if decorative {
                    ""
                } else {
                    attrs
                        .get("alt")
                        .map(String::as_str)
                        .filter(|text| has_visible_text(text))
                        .unwrap_or("")
                };
                if let Some(src) = attrs.get("src").and_then(|u| sanitize_url(u)) {
                    let hidden = if decorative {
                        " aria-hidden=\"true\""
                    } else {
                        ""
                    };
                    let _ = write!(
                        out,
                        "<img src=\"{}\" alt=\"{}\"{hidden}>",
                        escape_html(&src),
                        escape_html(alt)
                    );
                } else if !has_visible_text(alt) {
                    // No usable src and no alt text: an empty
                    // aria-label names nothing (WCAG 4.1.2, #22028);
                    // hide the empty figure like a decorative image.
                    out.push_str("<figure aria-hidden=\"true\"></figure>");
                } else {
                    let _ = write!(
                        out,
                        "<figure aria-label=\"{}\">{}</figure>",
                        escape_html_attr(alt),
                        escape_html(alt)
                    );
                }
            }
            "list" => {
                let tag = match attr(attrs, "kind") {
                    Some("ordered") => "ol",
                    Some("description") => "dl",
                    _ => "ul",
                };
                write_html_wrapped(tag, "", None, children, opts, out);
            }
            "item" => write_html_wrapped("li", "", text.as_deref(), children, opts, out),
            "table" => {
                let table_caps = parse_table_caps(attrs);
                out.push_str("<table");
                if table_caps.any() {
                    let _ = write!(out, " data-table-caps=\"{}\"", table_caps.caps_list());
                }
                if let Some(ds) = table_caps.default_sort.as_deref() {
                    let _ = write!(out, " data-default-sort=\"{}\"", escape_html(ds));
                }
                out.push('>');
                if let Some(title) = attr(attrs, "title") {
                    let _ = write!(out, "<caption>{}</caption>", escape_html(title));
                }
                for child in sort_table_rows(children, table_caps.default_sort.as_deref()) {
                    lower_html_node(child, opts, out);
                }
                out.push_str("</table>");
            }
            "row" => write_html_wrapped("tr", "", None, children, opts, out),
            "cell" => {
                // #22028: header cells carry scope so assistive tech
                // associates them with their column (WCAG 1.3.1).
                if attrs.get("kind").map(String::as_str) == Some("header") {
                    out.push_str("<th scope=\"col\">");
                } else {
                    out.push_str("<td>");
                }
                if let Some(t) = text {
                    out.push_str(&escape_html(t));
                }
                for child in children {
                    lower_html_node(child, opts, out);
                }
                if attrs.get("kind").map(String::as_str) == Some("header") {
                    out.push_str("</th>");
                } else {
                    out.push_str("</td>");
                }
            }
            "split" => {
                // The wire attribute is `dir` (`Ui.split`, `id-core` layout);
                // `direction` is the older spelling, still read.
                let dir = attrs
                    .get("dir")
                    .or_else(|| attrs.get("direction"))
                    .map(String::as_str)
                    .unwrap_or("h");
                let _ = write!(
                    out,
                    "<div class=\"id-split\" data-direction=\"{}\">",
                    escape_html(dir)
                );
                lower_html_body(None, children, opts, out);
                out.push_str("</div>");
            }
            "status-bar" => {
                out.push_str("<footer class=\"id-status-bar\" role=\"status\">");
                if let Some(title) = attr_non_empty(attrs, "title") {
                    let _ = write!(
                        out,
                        "<span class=\"id-status-title\">{}</span> ",
                        escape_html(title)
                    );
                }
                lower_html_body(text.as_deref(), children, opts, out);
                out.push_str("</footer>");
            }
            "nav" => {
                let label = attrs
                    .get("title")
                    .map(String::as_str)
                    .filter(|t| has_visible_text(t))
                    .unwrap_or("Navigation");
                let _ = write!(out, "<nav aria-label=\"{}\">", escape_html(label));
                for child in children {
                    lower_html_node(child, opts, out);
                }
                out.push_str("</nav>");
            }
            "strong" => {
                out.push_str("<strong>");
                if let Some(t) = text {
                    out.push_str(&escape_html(t));
                }
                for child in children {
                    lower_html_node(child, opts, out);
                }
                out.push_str("</strong>");
            }
            "emphasis" => {
                out.push_str("<em>");
                if let Some(t) = text {
                    out.push_str(&escape_html(t));
                }
                for child in children {
                    lower_html_node(child, opts, out);
                }
                out.push_str("</em>");
            }
            "strike" => write_html_wrapped("del", "", text.as_deref(), children, opts, out),
            "mark" => write_html_wrapped("mark", "", text.as_deref(), children, opts, out),
            "dim" | "opacity" => {
                let op = parse_opacity_attr(attrs);
                let extra = format!(" class=\"id-dim\" style=\"opacity:{op:.2}\"");
                write_html_wrapped("span", &extra, text.as_deref(), children, opts, out);
            }
            "code" | "pre" => {
                let _ = write!(out, "<{kind}>");
                if let Some(t) = text {
                    out.push_str(&escape_html(t));
                }
                for child in children {
                    lower_html_node(child, opts, out);
                }
                let _ = write!(out, "</{kind}>");
            }
            "alert" => {
                out.push_str("<div role=\"alert\" class=\"id-alert\">");
                if let Some(t) = text {
                    out.push_str(&escape_html(t));
                }
                for child in children {
                    lower_html_node(child, opts, out);
                }
                out.push_str("</div>");
            }
            "strong" => write_html_wrapped("strong", "", text.as_deref(), children, opts, out),
            "emphasis" => write_html_wrapped("em", "", text.as_deref(), children, opts, out),
            "code" | "pre" => write_html_wrapped(kind, "", text.as_deref(), children, opts, out),
            "alert" => write_html_wrapped(
                "div",
                " role=\"alert\" class=\"id-alert\"",
                text.as_deref(),
                children,
                opts,
                out,
            ),
            "divider" => out.push_str("<hr>"),
            composite_kind if composite::COMPOSITE_KINDS.contains(&composite_kind) => {
                composite::lower_html_composite(kind, attrs, text.as_deref(), children, opts, out);
            }
            "meter" | "badge" | "toast" | "sparkline" | "tree" | "tree-item" | "audio-cue"
            | "speech-utterance" | "music-score" | "ambient-loop" | "spatial-source" => {
                lower_html_v2(kind, attrs, text.as_deref(), children, opts, out);
            }
            "text" | "note" => {
                out.push_str("<p>");
                if let Some(t) = text {
                    out.push_str(&escape_html(t));
                }
                for child in children {
                    lower_html_node(child, opts, out);
                }
                out.push_str("</p>");
            }
            _ => {
                let _ = write!(out, "<section data-kind=\"{}\">", escape_html_attr(kind));
                if let Some(title) = attr(attrs, "title") {
                    let _ = write!(out, "<h2>{}</h2>", escape_html(title));
                }
                lower_html_body(text.as_deref(), children, opts, out);
                out.push_str("</section>");
            }
        },
    }
}

/// Native HTML for the `semantic/2` kinds in [`crate::semantic_v2`]. Each
/// form keeps its values readable without CSS or graphics: a `meter`
/// prints its numbers beside the `<meter>`, and a `sparkline` carries its
/// points in a data table.
fn lower_html_v2(
    kind: &str,
    attrs: &BTreeMap<String, String>,
    text: Option<&str>,
    children: &[SemanticDocNode],
    opts: &mut HtmlLowerContext<'_>,
    out: &mut String,
) {
    use crate::semantic_v2 as v2;
    match kind {
        "meter" => {
            let label = attrs
                .get("label")
                .map(|l| l.trim())
                .filter(|l| has_visible_text(l))
                .unwrap_or("Meter");
            let unit = attrs
                .get("unit")
                .map(|u| u.trim())
                .filter(|u| has_visible_text(u))
                .map(|u| format!(" {u}"))
                .unwrap_or_default();
            if let Some((min, value, max)) = v2::meter_values(attrs) {
                let reading = v2::meter_number(value);
                let maximum = v2::meter_number(max);
                let percent = v2::meter_percent(min, value, max);
                let shown = format!("{reading}/{maximum}{unit} ({percent}%)");
                let accessible_value = if unit.is_empty() {
                    String::new()
                } else {
                    let value_text = format!("{reading}{unit} of {maximum}{unit} ({percent}%)");
                    format!(r#" aria-valuetext="{}""#, escape_html(&value_text))
                };
                let _ = write!(
                    out,
                    "<p class=\"id-meter\"><span>{label}</span> \
                     <meter min=\"{min}\" max=\"{max}\" value=\"{value}\" aria-label=\"{label}\"{accessible_value}>{shown}</meter> \
                     <span>{shown}</span></p>",
                    label = escape_html(label),
                    shown = escape_html(&shown),
                );
            } else {
                let _ = write!(
                    out,
                    "<p class=\"id-meter\"><span>{}</span> unknown</p>",
                    escape_html(label)
                );
            }
        }
        "badge" | "toast" => {
            let tone = v2::tone(attrs);
            let tone_attr = tone
                .map(|t| format!(" data-tone=\"{t}\""))
                .unwrap_or_default();
            if kind == "badge" {
                let _ = write!(out, "<span class=\"id-badge\"{tone_attr}>");
            } else {
                let role = if tone == Some("error") {
                    "role=\"alert\""
                } else {
                    "role=\"status\" aria-live=\"polite\""
                };
                let _ = write!(out, "<div class=\"id-toast\" {role}{tone_attr}>");
            }
            if let Some(t) = tone {
                let _ = write!(out, "<span class=\"id-tone\">{t}: </span>");
            }
            if let Some(t) = text {
                out.push_str(&escape_html(t));
            }
            for child in children {
                lower_html_node(child, opts, out);
            }
            out.push_str(if kind == "badge" { "</span>" } else { "</div>" });
        }
        "sparkline" => {
            let title = attrs
                .get("title")
                .map(|t| t.trim())
                .filter(|t| has_visible_text(t))
                .unwrap_or("Series");
            let unit = attrs
                .get("unit")
                .map(|u| u.trim())
                .filter(|u| has_visible_text(u))
                .map(|u| format!(" {u}"))
                .unwrap_or_default();
            let points = attrs.get("points").and_then(|p| v2::parse_points(p));
            let Some((points, (lo, hi, last))) =
                points.and_then(|p| v2::sparkline_summary(&p).map(|s| (p, s)))
            else {
                let _ = write!(
                    out,
                    "<p class=\"id-sparkline\">{}: no data</p>",
                    escape_html(title)
                );
                return;
            };
            let summary = format!(
                "{title}: min {}, max {}, last {}{unit}",
                v2::format_number(lo),
                v2::format_number(hi),
                v2::format_number(last)
            );
            let value_header = if unit.is_empty() {
                "Value".to_owned()
            } else {
                format!("Value ({})", unit.trim_start())
            };
            let _ = write!(
                out,
                "<figure class=\"id-sparkline\"><figcaption>{}</figcaption>\
                 <svg role=\"img\" aria-label=\"{}\" viewBox=\"0 0 100 20\" \
                 preserveAspectRatio=\"none\" width=\"100\" height=\"20\">\
                 <polyline fill=\"none\" stroke=\"currentColor\" points=\"{}\"/></svg>\
                 <details><summary>Data for {}</summary><table><tr><th scope=\"col\">#</th><th scope=\"col\">{}</th></tr>",
                escape_html(title),
                escape_html(&summary),
                sparkline_polyline(&points, lo, hi),
                escape_html(title),
                escape_html(&value_header),
            );
            for (i, v) in points.iter().enumerate() {
                let _ = write!(
                    out,
                    "<tr><td>{}</td><td>{}</td></tr>",
                    i + 1,
                    v2::format_exact_value(*v)
                );
            }
            out.push_str("</table></details></figure>");
        }
        "tree" => {
            match v2::tree_title(attrs) {
                Some(name) => {
                    let _ = write!(
                        out,
                        "<ul role=\"tree\" aria-label=\"{}\">",
                        escape_html(&name)
                    );
                }
                None => out.push_str("<ul role=\"tree\">"),
            }
            for child in children {
                lower_html_tree_child(child, opts, out);
            }
            out.push_str("</ul>");
        }
        "audio-cue" => {
            let caption = v2::audio_cue_caption(attrs);
            out.push_str("<span class=\"id-audio-cue\" role=\"status\" aria-live=\"polite\" data-audio-cue=\"1\"");
            if let Some(cue_id) = attrs
                .get("cue")
                .or_else(|| attrs.get("id"))
                .and_then(|value| v2::one_line_text(value))
            {
                let _ = write!(out, " data-cue=\"{}\"", escape_html(&cue_id));
            }
            if let Some(gain) = v2::audio_cue_gain(attrs) {
                let _ = write!(out, " data-gain=\"{}\"", v2::format_number(gain));
            }
            let _ = write!(out, ">[{}]</span>", escape_html(&caption));
        }
        "speech-utterance" => {
            let (speaker, words) = v2::speech_parts(attrs, text, children);
            out.push_str("<p class=\"id-speech\" role=\"status\" aria-live=\"polite\">");
            if let Some(speaker) = speaker {
                let _ = write!(out, "<strong>{}: </strong>", escape_html(&speaker));
            }
            let _ = write!(out, "{}</p>", escape_html(&words));
        }
        "music-score" => {
            let label = v2::music_score_label(attrs);
            let summary = v2::music_score_summary(attrs);
            let _ = write!(
                out,
                "<div class=\"id-music-score\" role=\"region\" aria-label=\"{}\" data-music-score=\"1\"",
                escape_html(&label)
            );
            if let Some(fmt) = v2::music_score_format(attrs) {
                let _ = write!(out, " data-format=\"{fmt}\"");
            }
            if let Some(tempo) = v2::music_score_tempo(attrs) {
                let _ = write!(out, " data-tempo=\"{}\"", v2::format_number(tempo));
            }
            let _ = write!(out, ">{}</div>", escape_html(&summary));
        }
        "ambient-loop" => {
            let summary = v2::ambient_loop_summary(attrs);
            out.push_str("<div class=\"id-ambient-loop\" role=\"status\" data-ambient-loop=\"1\"");
            if let Some(gain) = v2::ambient_loop_gain(attrs) {
                let _ = write!(out, " data-gain=\"{}\"", v2::format_number(gain));
            }
            let _ = write!(out, ">{}</div>", escape_html(&summary));
        }
        "spatial-source" => {
            let summary = v2::spatial_source_summary(attrs);
            out.push_str("<span class=\"id-spatial-source\" data-spatial-source=\"1\"");
            if let Some([x, y, z]) = v2::spatial_source_coords(attrs) {
                let _ = write!(
                    out,
                    " data-x=\"{}\" data-y=\"{}\" data-z=\"{}\"",
                    v2::format_exact_value(x),
                    v2::format_exact_value(y),
                    v2::format_exact_value(z)
                );
            }
            let _ = write!(out, ">{}</span>", escape_html(&summary));
        }
        "tree-item" => {
            let label = attrs
                .get("label")
                .map(|l| l.trim())
                .filter(|l| !l.is_empty())
                .or_else(|| text.map(str::trim).filter(|t| !t.is_empty()))
                .unwrap_or("(item)");
            let nested: Vec<&SemanticDocNode> = children
                .iter()
                .filter(|c| !matches!(c, SemanticDocNode::Text(s) if s.trim().is_empty()))
                .collect();
            if nested.is_empty() {
                let _ = write!(out, "<li role=\"treeitem\">{}</li>", escape_html(label));
            } else {
                // `<details>` opens and closes without script, so a branch
                // marked `expanded = "false"` starts closed but stays
                // reachable.
                let open = attrs.get("expanded").map(|e| e.trim()) != Some("false");
                let _ = write!(
                    out,
                    "<li role=\"treeitem\"><details{}><summary>{}</summary><ul role=\"group\">",
                    if open { " open" } else { "" },
                    escape_html(label),
                );
                for child in nested {
                    lower_html_tree_child(child, opts, out);
                }
                out.push_str("</ul></details></li>");
            }
        }
        _ => {}
    }
}

/// A `tree` or `tree-item` child: a `tree-item` renders as its own
/// `<li>`; anything else is wrapped in one so the list stays valid.
fn lower_html_tree_child(
    child: &SemanticDocNode,
    opts: &mut HtmlLowerContext<'_>,
    out: &mut String,
) {
    match child {
        SemanticDocNode::Element { kind, .. } if kind == "tree-item" => {
            lower_html_node(child, opts, out);
        }
        SemanticDocNode::Text(s) if s.trim().is_empty() => {}
        other => {
            out.push_str("<li>");
            lower_html_node(other, opts, out);
            out.push_str("</li>");
        }
    }
}

#[allow(
    clippy::cast_precision_loss,
    reason = "a sparkline holds at most 512 points, far below f64's exact integer range"
)]
fn sparkline_polyline(points: &[f64], lo: f64, hi: f64) -> String {
    let mut out = String::new();
    let last = points.len().saturating_sub(1).max(1) as f64;
    for (i, v) in points.iter().enumerate() {
        let x = if points.len() == 1 {
            50.0
        } else {
            (i as f64) * 100.0 / last
        };
        let y = if hi > lo {
            crate::semantic_v2::finite_range_fraction(*v, lo, hi).mul_add(-20.0, 20.0)
        } else {
            10.0
        };
        if i > 0 {
            out.push(' ');
        }
        let _ = write!(
            out,
            "{},{}",
            crate::semantic_v2::format_number(x),
            crate::semantic_v2::format_number(y)
        );
    }
    out
}

fn strip_ctrl(s: &str) -> String {
    // Terminal/Gopher/Gemini text goes through here, not escape_html:
    // BiDi embedding/override/isolate controls are format characters,
    // not is_control(), so they need the same explicit strip (#22028).
    s.chars()
        .filter(|&c| (!c.is_control() || c == ' ') && !is_directional_formatting(c))
        .collect()
}

/// Lower a [`SemanticDoc`] into terminal TUI or escape-free plain text.
///
/// Emits box-drawn ANSI output when `opts.ansi` is `true`, and strictly
/// escape-free plain text (zero `0x1B`/`U+009B` bytes and zero CSI/OSC
/// parameter residue) when `opts.ansi` is `false`, numbering links `[1]`,
/// `[2]`, ... for keyboard navigation.
#[must_use]
pub fn lower_semantic_terminal(
    doc: &SemanticDoc,
    opts: TerminalLowerOptions,
) -> TerminalLowerOutput {
    let mut out_lines = Vec::new();
    let mut links = Vec::new();
    let rule = "─".repeat(opts.width.clamp(16, 120));

    if !doc.title.trim().is_empty() {
        let title = strip_ansi_and_ctrl(&doc.title);
        if opts.ansi {
            out_lines.push(format!("\x1b[1;36m{title}\x1b[0m"));
            out_lines.push(rule);
        } else {
            out_lines.push(title);
            out_lines.push("-".repeat(opts.width.clamp(16, 80)));
        }
    }
    let root = crate::semantic_v2::degrade_cow(&doc.root, crate::semantic_v2::Charset::Unicode);
    lower_term_node(&root, 0, opts, &mut links, &mut out_lines);
    if !doc.actions.is_empty() {
        let labels: Vec<String> = doc
            .actions
            .iter()
            .enumerate()
            .map(|(i, a)| format!("[A{}] {}", i + 1, strip_ansi_and_ctrl(&a.label)))
            .collect();
        out_lines.push(labels.join("  "));
    }

    TerminalLowerOutput {
        text: out_lines.join("\n"),
        links,
    }
}

fn lower_term_children(
    text: Option<&str>,
    children: &[SemanticDocNode],
    pad: &str,
    depth: usize,
    opts: TerminalLowerOptions,
    links: &mut Vec<(usize, String)>,
    out_lines: &mut Vec<String>,
) {
    if let Some(t) = text {
        let clean = strip_ansi_and_ctrl(t);
        if !clean.trim().is_empty() {
            out_lines.push(format!("{pad}  {clean}"));
        }
    }
    for child in children {
        lower_term_node(child, depth + 1, opts, links, out_lines);
    }
}

fn lower_term_node(
    node: &SemanticDocNode,
    depth: usize,
    opts: TerminalLowerOptions,
    links: &mut Vec<(usize, String)>,
    out_lines: &mut Vec<String>,
) {
    let pad = "  ".repeat(depth.min(6));
    match node {
        SemanticDocNode::Text(s) => {
            let clean = strip_ansi_and_ctrl(s);
            if !clean.trim().is_empty() {
                out_lines.push(format!("{pad}{clean}"));
            }
        }
        SemanticDocNode::Element {
            kind,
            attrs,
            text,
            children,
        } => match kind.as_str() {
            "document" | "page" | "section" => {
                if let Some(title) = attr(attrs, "title") {
                    let clean = strip_ansi_and_ctrl(title);
                    if !clean.trim().is_empty() {
                        out_lines.push(if opts.ansi {
                            format!("{pad}\x1b[1m== {clean} ==\x1b[0m")
                        } else {
                            format!("{pad}== {clean} ==")
                        });
                    }
                }
                if let Some(t) = text {
                    let clean = strip_ansi_and_ctrl(t);
                    if !clean.trim().is_empty() {
                        out_lines.push(format!("{pad}{clean}"));
                    }
                }
                for child in children {
                    lower_term_node(child, depth + 1, opts, links, out_lines);
                }
            }
            "nav" => {
                let title =
                    strip_ansi_and_ctrl(attr_non_empty(attrs, "title").unwrap_or("Navigation"));
                out_lines.push(if opts.ansi {
                    format!("{pad}\x1b[1;34mNav: {title}\x1b[0m")
                } else {
                    format!("{pad}Nav: {title}")
                });
                lower_term_children(
                    text.as_deref(),
                    children,
                    &pad,
                    depth,
                    opts,
                    links,
                    out_lines,
                );
            }
            "heading" => {
                let mut t = String::new();
                flatten_text(node, &mut t);
                if !t.trim().is_empty() {
                    out_lines.push(if opts.ansi {
                        format!("{pad}\x1b[1m{t}\x1b[0m")
                    } else {
                        format!("{pad}# {t}")
                    });
                }
            }
            "link" => {
                let mut label = String::new();
                flatten_text(node, &mut label);
                let target = attr(attrs, "to")
                    .or_else(|| attr(attrs, "href"))
                    .and_then(sanitize_url)
                    .map(|u| strip_ansi_and_ctrl(&u))
                    .unwrap_or_default();
                let idx = links.len() + 1;
                links.push((idx, target.clone()));
                out_lines.push(if opts.ansi {
                    format!("{pad}\x1b[34m[{idx}]\x1b[0m {label} ({target})")
                } else {
                    format!("{pad}[{idx}] {label} ({target})")
                });
            }
            "form" => {
                if let Some(lbl) =
                    attr_non_empty(attrs, "title").or_else(|| attr_non_empty(attrs, "action"))
                {
                    let clean = strip_ansi_and_ctrl(lbl);
                    out_lines.push(if opts.ansi {
                        format!("{pad}\x1b[1mForm: {clean}\x1b[0m")
                    } else {
                        format!("{pad}Form: {clean}")
                    });
                }
                lower_term_children(
                    text.as_deref(),
                    children,
                    &pad,
                    depth,
                    opts,
                    links,
                    out_lines,
                );
            }
            "field" => {
                let name = attr(attrs, "name")
                    .or_else(|| attr(attrs, "id"))
                    .unwrap_or("field");
                let label = strip_ansi_and_ctrl(attr_or(attrs, "label", name));
                let raw_val = strip_ansi_and_ctrl(attr_or(attrs, "value", ""));
                let is_secret = matches!(attr(attrs, "kind"), Some("password" | "secret"));
                let display_val = if is_secret && !raw_val.is_empty() {
                    "***"
                } else {
                    &raw_val
                };
                out_lines.push(format!("{pad}{label}: [{display_val}]"));
            }
            "button" => {
                // #22028: a whitespace-only label is no accessible name
                // (WCAG 4.1.2); fall through to the default.
                let label = text
                    .as_deref()
                    .filter(|t| !t.trim().is_empty())
                    .or_else(|| {
                        attrs
                            .get("label")
                            .map(String::as_str)
                            .filter(|t| !t.trim().is_empty())
                    })
                    .unwrap_or("Submit");
                out_lines.push(format!("{pad}< {} >", strip_ctrl(label)));
            }
            "embed-slot" => {
                let app = strip_ansi_and_ctrl(attr_or(attrs, "app", "app"));
                let fb = strip_ansi_and_ctrl(attr_or(attrs, "fallback", ""));
                out_lines.push(format!("{pad}[Embed: {app}] {fb}"));
            }
            "list" => {
                for child in children {
                    lower_term_node(child, depth + 1, opts, links, out_lines);
                }
            }
            "item" => {
                if let Some(s) = text {
                    let t = strip_ansi_and_ctrl(s);
                    if !t.trim().is_empty() {
                        out_lines.push(format!("{pad}* {t}"));
                    }
                }
                for child in children {
                    lower_term_node(child, depth + 1, opts, links, out_lines);
                }
            }
            "table" => {
                let table_caps = parse_table_caps(attrs);
                if let Some(title) = attr_non_empty(attrs, "title") {
                    let clean = strip_ansi_and_ctrl(title);
                    out_lines.push(if opts.ansi {
                        format!("{pad}\x1b[1mTable: {clean}\x1b[0m")
                    } else {
                        format!("{pad}Table: {clean}")
                    });
                }
                for child in sort_table_rows(children, table_caps.default_sort.as_deref()) {
                    lower_term_node(child, depth + 1, opts, links, out_lines);
                }
            }
            "row" => {
                let cells: Vec<String> = children
                    .iter()
                    .map(|c| {
                        let mut s = String::new();
                        flatten_text(c, &mut s);
                        s.trim().to_owned()
                    })
                    .collect();
                if !cells.is_empty() {
                    out_lines.push(format!("{pad}| {} |", cells.join(" | ")));
                }
            }
            "cell" => {
                let mut t = String::new();
                flatten_text(node, &mut t);
                if !t.trim().is_empty() {
                    out_lines.push(format!("{pad}{}", t.trim()));
                }
            }
            "image" => {
                let alt = strip_ansi_and_ctrl(attr_or(attrs, "alt", "image"));
                if let Some(src) = attr(attrs, "src")
                    .and_then(sanitize_url)
                    .map(|u| strip_ansi_and_ctrl(&u))
                    .filter(|s| !s.is_empty())
                {
                    out_lines.push(format!("{pad}[Image: {alt}] ({src})"));
                } else {
                    out_lines.push(format!("{pad}[Image: {alt}]"));
                }
            }
            "text" => {
                if let Some(t) = text {
                    let clean = strip_ansi_and_ctrl(t);
                    if !clean.trim().is_empty() {
                        out_lines.push(format!("{pad}{clean}"));
                    }
                }
                for child in children {
                    lower_term_node(child, depth + 1, opts, links, out_lines);
                }
            }
            "strong" | "emphasis" | "strike" | "mark" | "dim" | "opacity" | "note" | "code" => {
                let mut t = String::new();
                flatten_text(node, &mut t);
                if !t.trim().is_empty() {
                    let line = match (kind.as_str(), opts.ansi) {
                        ("strong", true) => format!("{pad}\x1b[1m{t}\x1b[0m"),
                        ("strong", false) => format!("{pad}**{t}**"),
                        ("emphasis", true) => format!("{pad}\x1b[3m{t}\x1b[0m"),
                        ("emphasis", false) => format!("{pad}_{t}_"),
                        ("strike", true) => format!("{pad}\x1b[9m{t}\x1b[0m"),
                        ("strike", false) => format!("{pad}~{t}~"),
                        ("mark", true) => format!("{pad}\x1b[7m{t}\x1b[0m"),
                        ("mark", false) => format!("{pad}[!{t}]"),
                        ("dim" | "opacity", true) => format!("{pad}\x1b[2m{t}\x1b[0m"),
                        ("dim" | "opacity", false) => format!("{pad}{t}"),
                        ("note", true) => format!("{pad}\x1b[2mNote: {t}\x1b[0m"),
                        ("note", false) => format!("{pad}Note: {t}"),
                        (_, true) => format!("{pad}\x1b[7m {t} \x1b[0m"),
                        (_, false) => format!("{pad}`{t}`"),
                    };
                    out_lines.push(line);
                }
            }
            "alert" => {
                let alert_kind = strip_ansi_and_ctrl(attr_or(attrs, "kind", "info"));
                let mut t = String::new();
                flatten_text(node, &mut t);
                out_lines.push(if opts.ansi {
                    let color = match alert_kind.as_str() {
                        "error" => "1;31",
                        "warning" => "1;33",
                        "success" => "1;32",
                        _ => "1;36",
                    };
                    format!("{pad}\x1b[{color}m[ALERT:{alert_kind}] {t}\x1b[0m")
                } else {
                    format!("{pad}[ALERT:{alert_kind}] {t}")
                });
            }
            "pre" => {
                let mut raw = String::new();
                flatten_raw_multiline(node, &mut raw);
                for raw_line in raw.lines() {
                    out_lines.push(format!("{pad}  {}", strip_ansi_and_ctrl_line(raw_line)));
                }
            }
            "panel" | "card" => {
                let title = strip_ansi_and_ctrl(attr_or(attrs, "title", kind));
                out_lines.push(if opts.ansi {
                    format!("{pad}┌─ {title} ─┐")
                } else {
                    format!("{pad}+- {title} -+")
                });
                lower_term_children(
                    text.as_deref(),
                    children,
                    &pad,
                    depth,
                    opts,
                    links,
                    out_lines,
                );
            }
            "split" => {
                let dir = strip_ansi_and_ctrl(
                    attr(attrs, "dir")
                        .or_else(|| attr(attrs, "direction"))
                        .unwrap_or("h"),
                );
                out_lines.push(format!("{pad}[Split: {dir}]"));
                for child in children {
                    lower_term_node(child, depth + 1, opts, links, out_lines);
                }
            }
            "divider" => {
                out_lines.push(format!("{pad}---"));
            }
            composite_kind if composite::COMPOSITE_KINDS.contains(&composite_kind) => {
                composite::lower_term_composite(
                    composite_kind,
                    attrs,
                    text.as_deref(),
                    children,
                    depth,
                    opts,
                    links,
                    out_lines,
                );
            }
            _ => {
                if let Some(title) = attrs.get("title")
                    && !title.trim().is_empty()
                {
                    out_lines.push(format!("{pad}== {} ==", strip_ctrl(title)));
                }
                if let Some(t) = text
                    && !t.trim().is_empty()
                {
                    out_lines.push(format!("{pad}{}", strip_ctrl(t)));
                }
                for child in children {
                    lower_term_node(child, depth + 1, opts, links, out_lines);
                }
            }
        },
    }
}

/// Lower a [`SemanticDoc`] into RFC 1436 Gopher menu lines (`i`, `0`, `1`,
/// `7`, `h`), ending with the canonical `.\r\n` terminator.
#[must_use]
pub fn lower_semantic_gopher(doc: &SemanticDoc, opts: &GopherLowerOptions) -> String {
    let mut out = String::new();
    let host = sanitize_gopher_field(&opts.host);
    let port = opts.port;

    if !doc.title.trim().is_empty() {
        let _ = write!(
            out,
            "i{}\tfake\t(NULL)\t0\r\n",
            sanitize_gopher_field(&doc.title)
        );
    }
    let root = crate::semantic_v2::degrade_cow(&doc.root, crate::semantic_v2::Charset::Ascii);
    lower_gopher_node(&root, opts, &host, port, &mut out);
    for act in &doc.actions {
        let sel = format!(
            "{}/action/{}",
            opts.base_selector.trim_end_matches('/'),
            sanitize_gopher_field(&act.action)
        );
        let _ = write!(
            out,
            "1{}\t{}\t{}\t{}\r\n",
            sanitize_gopher_field(&act.label),
            sel,
            host,
            port
        );
    }
    out.push_str(".\r\n");
    out
}

fn lower_gopher_node(
    node: &SemanticDocNode,
    opts: &GopherLowerOptions,
    host: &str,
    port: u16,
    out: &mut String,
) {
    match node {
        SemanticDocNode::Text(s) => {
            let clean = sanitize_gopher_field(s);
            if !clean.trim().is_empty() {
                let _ = write!(out, "i{clean}\tfake\t(NULL)\t0\r\n");
            }
        }
        SemanticDocNode::Element {
            kind,
            attrs,
            text,
            children,
        } => match kind.as_str() {
            "link" => {
                let mut label = String::new();
                flatten_text(node, &mut label);
                let label = sanitize_gopher_field(&label);
                let target = attrs
                    .get("to")
                    .or_else(|| attrs.get("href"))
                    .and_then(|u| sanitize_url(u))
                    .unwrap_or_else(|| "/".to_owned());
                if target.starts_with("http://") || target.starts_with("https://") {
                    let _ = write!(
                        out,
                        "h{label}\tURL:{}\t{host}\t{port}\r\n",
                        sanitize_gopher_field(&target)
                    );
                } else {
                    let item_type = if target.ends_with(".txt") || target.ends_with(".md") {
                        '0'
                    } else {
                        '1'
                    };
                    let _ = write!(
                        out,
                        "{item_type}{label}\t{}\t{host}\t{port}\r\n",
                        sanitize_gopher_field(&target)
                    );
                }
            }
            "form" => {
                let title = attrs
                    .get("title")
                    .map(String::as_str)
                    .unwrap_or("Submit Input");
                let action = attrs
                    .get("action")
                    .and_then(|u| sanitize_url(u))
                    .unwrap_or_else(|| {
                        format!("{}/input", opts.base_selector.trim_end_matches('/'))
                    });
                let _ = write!(
                    out,
                    "7{}\t{}\t{host}\t{port}\r\n",
                    sanitize_gopher_field(title),
                    sanitize_gopher_field(&action)
                );
            }
            composite_kind if composite::COMPOSITE_KINDS.contains(&composite_kind) => {
                composite_line::lower_gopher_composite(
                    composite_kind,
                    attrs,
                    text.as_deref(),
                    children,
                    opts,
                    host,
                    port,
                    out,
                );
            }
            "embed-slot" => {
                let app = attrs.get("app").map(String::as_str).unwrap_or("app");
                let fb = attrs.get("fallback").map(String::as_str).unwrap_or(app);
                let sel = format!("/apps/{}", sanitize_gopher_field(app));
                let _ = write!(
                    out,
                    "1{}\t{sel}\t{host}\t{port}\r\n",
                    sanitize_gopher_field(fb)
                );
            }
            "table" => {
                let table_caps = parse_table_caps(attrs);
                if let Some(title) = attr_non_empty(attrs, "title") {
                    let _ = write!(
                        out,
                        "i=== {} ===\tfake\t(NULL)\t0\r\n",
                        sanitize_gopher_field(title)
                    );
                }
                for child in sort_table_rows(children, table_caps.default_sort.as_deref()) {
                    lower_gopher_node(child, opts, host, port, out);
                }
            }
            "strike" => {
                let mut t = String::new();
                flatten_text(node, &mut t);
                let clean = sanitize_gopher_field(&t);
                if !clean.trim().is_empty() {
                    let _ = write!(out, "i~{clean}~\tfake\t(NULL)\t0\r\n");
                }
            }
            "mark" => {
                let mut t = String::new();
                flatten_text(node, &mut t);
                let clean = sanitize_gopher_field(&t);
                if !clean.trim().is_empty() {
                    let _ = write!(out, "i[!{clean}]\tfake\t(NULL)\t0\r\n");
                }
            }
            "divider" => out.push_str("i---\tfake\t(NULL)\t0\r\n"),
            _ => {
                if let Some(title) = attr_non_empty(attrs, "title") {
                    let _ = write!(
                        out,
                        "i=== {} ===\tfake\t(NULL)\t0\r\n",
                        sanitize_gopher_field(title)
                    );
                }
                if let Some(t) = text {
                    let clean = sanitize_gopher_field(t);
                    if !clean.trim().is_empty() {
                        let _ = write!(out, "i{clean}\tfake\t(NULL)\t0\r\n");
                    }
                }
                for child in children {
                    lower_gopher_node(child, opts, host, port, out);
                }
            }
        },
    }
}

/// Lower a [`SemanticDoc`] into `text/gemini` Gemtext (`#`, `*`, `=>`, `>`)
/// plus extracted `10` (normal) / `11` (sensitive) input prompt definitions.
#[must_use]
pub fn lower_semantic_gemini(doc: &SemanticDoc, base_route: &str) -> GeminiLowerOutput {
    let mut body = String::new();
    let mut input_prompts = Vec::new();
    if !doc.title.trim().is_empty() {
        let _ = writeln!(body, "# {}", strip_ctrl(&doc.title));
        body.push('\n');
    }
    let root = crate::semantic_v2::degrade_cow(&doc.root, crate::semantic_v2::Charset::Unicode);
    lower_gemini_node(&root, base_route, &mut body, &mut input_prompts);
    for act in &doc.actions {
        let route = format!(
            "{}/action/{}",
            base_route.trim_end_matches('/'),
            strip_ctrl(&act.action)
        );
        let _ = writeln!(body, "=> {route} {}", strip_ctrl(&act.label));
    }
    GeminiLowerOutput {
        body,
        input_prompts,
    }
}

fn lower_gemini_node(
    node: &SemanticDocNode,
    base_route: &str,
    body: &mut String,
    prompts: &mut Vec<(String, String, bool)>,
) {
    match node {
        SemanticDocNode::Text(s) => {
            let clean = strip_ctrl(s);
            if !clean.trim().is_empty() {
                let _ = writeln!(body, "{clean}");
            }
        }
        SemanticDocNode::Element {
            kind,
            attrs,
            text,
            children,
        } => match kind.as_str() {
            "heading" => {
                let lvl = attrs
                    .get("level")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(2)
                    .clamp(1, 3);
                let mut t = String::new();
                flatten_text(node, &mut t);
                if !t.trim().is_empty() {
                    let hashes = "#".repeat(lvl);
                    let _ = writeln!(body, "{hashes} {t}");
                }
            }
            "link" => {
                let mut label = String::new();
                flatten_text(node, &mut label);
                let target = attrs
                    .get("to")
                    .or_else(|| attrs.get("href"))
                    .and_then(|u| sanitize_url(u))
                    .unwrap_or_else(|| "/".to_owned());
                let _ = writeln!(body, "=> {target} {label}");
            }
            "field" => {
                let name = attrs
                    .get("name")
                    .or_else(|| attrs.get("id"))
                    .map(String::as_str)
                    .unwrap_or("input");
                let label = attrs.get("label").map(String::as_str).unwrap_or(name);
                let sensitive = matches!(
                    attrs.get("kind").map(String::as_str),
                    Some("secret" | "password")
                );
                let route = format!(
                    "{}/input/{}",
                    base_route.trim_end_matches('/'),
                    strip_ctrl(name)
                );
                prompts.push((route.clone(), strip_ctrl(label), sensitive));
                let tag = if sensitive { " [sensitive]" } else { "" };
                let _ = writeln!(body, "=> {route} Input: {}{tag}", strip_ctrl(label));
            }
            "item" => {
                let mut t = String::new();
                flatten_text(node, &mut t);
                if !t.trim().is_empty() {
                    let _ = writeln!(body, "* {t}");
                }
            }
            "alert" | "note" => {
                let mut t = String::new();
                flatten_text(node, &mut t);
                if !t.trim().is_empty() {
                    let _ = writeln!(body, "> {t}");
                }
            }
            composite_kind if composite::COMPOSITE_KINDS.contains(&composite_kind) => {
                composite_line::lower_gemini_composite(
                    composite_kind,
                    attrs,
                    text.as_deref(),
                    children,
                    base_route,
                    body,
                    prompts,
                );
            }
            "table" => {
                let table_caps = parse_table_caps(attrs);
                if let Some(title) = attr_non_empty(attrs, "title") {
                    let _ = writeln!(body, "## {}", strip_ctrl(title));
                }
                for child in sort_table_rows(children, table_caps.default_sort.as_deref()) {
                    lower_gemini_node(child, base_route, body, prompts);
                }
            }
            "strike" => {
                let mut t = String::new();
                flatten_text(node, &mut t);
                let clean = strip_ctrl(&t);
                if !clean.trim().is_empty() {
                    let _ = writeln!(body, "~{clean}~");
                }
            }
            "mark" => {
                let mut t = String::new();
                flatten_text(node, &mut t);
                let clean = strip_ctrl(&t);
                if !clean.trim().is_empty() {
                    let _ = writeln!(body, "[!{clean}]");
                }
            }
            "embed-slot" => {
                let app = attrs.get("app").map(String::as_str).unwrap_or("app");
                let fb = attrs.get("fallback").map(String::as_str).unwrap_or(app);
                let _ = writeln!(body, "=> /apps/{} {}", strip_ctrl(app), strip_ctrl(fb));
            }
            _ => {
                if let Some(title) = attrs.get("title")
                    && !title.trim().is_empty()
                {
                    let _ = writeln!(body, "## {}", strip_ctrl(title));
                }
                if let Some(t) = text
                    && !t.trim().is_empty()
                {
                    let _ = writeln!(body, "{}", strip_ctrl(t));
                }
                for child in children {
                    lower_gemini_node(child, base_route, body, prompts);
                }
            }
        },
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn sample_doc(with_wasm_embed: bool) -> SemanticDoc {
        let mut children = vec![
            SemanticDocNode::Element {
                kind: "heading".into(),
                attrs: BTreeMap::from([("level".into(), "1".into())]),
                text: Some("Bulletin".into()),
                children: vec![],
            },
            SemanticDocNode::Element {
                kind: "link".into(),
                attrs: BTreeMap::from([("to".into(), "/thread/1".into())]),
                text: Some("Read Thread".into()),
                children: vec![],
            },
            SemanticDocNode::Element {
                kind: "field".into(),
                attrs: BTreeMap::from([
                    ("name".into(), "pass".into()),
                    ("label".into(), "Passphrase".into()),
                    ("kind".into(), "secret".into()),
                ]),
                text: None,
                children: vec![],
            },
        ];
        if with_wasm_embed {
            children.push(SemanticDocNode::Element {
                kind: "embed-slot".into(),
                attrs: BTreeMap::from([
                    ("kind".into(), "wasm".into()),
                    ("app".into(), "chess".into()),
                    ("slot".into(), "board".into()),
                    ("mode".into(), "embed".into()),
                    ("fallback".into(), "Chess Board (No JS)".into()),
                ]),
                text: None,
                children: vec![],
            });
        }
        SemanticDoc {
            title: "Forum".into(),
            root: SemanticDocNode::Element {
                kind: "page".into(),
                attrs: BTreeMap::from([("title".into(), "General".into())]),
                text: None,
                children,
            },
            actions: vec![SemanticDocAction {
                id: "new".into(),
                action: "compose".into(),
                label: "New Topic".into(),
            }],
        }
    }

    #[test]
    fn native_html_zero_wasm_and_wasm_in_html_embed() {
        let pure_html = lower_semantic_html(&sample_doc(false), &HtmlLowerOptions::default());
        assert!(pure_html.contains("data-id-surface=\"semantic-native\""));
        assert!(!pure_html.contains("WebAssembly"));
        assert!(!pure_html.contains("roc-wasm-app"));
        assert!(!pure_html.contains("<script"));

        let embed_html = lower_semantic_html(&sample_doc(true), &HtmlLowerOptions::default());
        assert!(embed_html.contains("<roc-wasm-app"));
        assert!(embed_html.contains("<noscript>"));
        assert!(embed_html.contains("Chess Board (No JS)"));
    }

    #[test]
    fn native_html_accessibility_styles_are_full_document_only() {
        let doc = sample_doc(false);
        let full = lower_semantic_html(&doc, &HtmlLowerOptions::default());
        assert!(full.contains("button:focus-visible"));
        assert!(full.contains("outline:3px solid"));
        assert!(full.contains(
            "button,input,select,textarea,summary{min-inline-size:24px;min-block-size:24px}"
        ));
        assert!(full.contains("@media (forced-colors:active)"));
        assert!(full.contains("outline-color:Highlight"));
        assert!(full.contains("@media (prefers-reduced-motion:reduce)"));
        assert!(full.contains("animation:none;transition:none;scroll-behavior:auto"));
        assert!(
            full.contains("<a class=\"id-skip-link\" href=\"#id-main\">Skip to main content</a>")
        );
        assert!(full.contains("<main id=\"id-main\" tabindex=\"-1\""));
        assert!(full.contains(".id-skip-link:focus-visible"));
        assert!(full.contains("New Topic"));

        let fragment = lower_semantic_html(
            &doc,
            &HtmlLowerOptions {
                full_document: false,
                ..HtmlLowerOptions::default()
            },
        );
        assert!(fragment.contains("New Topic"));
        assert!(!fragment.contains("<style>"));
        assert!(!fragment.contains("id-skip-link"));
    }

    #[test]
    fn native_html_uses_explicit_root_language_and_direction_only_for_the_full_document() {
        let mut doc = sample_doc(false);
        let default = lower_semantic_html(&doc, &HtmlLowerOptions::default());
        assert!(default.contains("<html lang=\"en\">"));

        if let SemanticDocNode::Element { attrs, .. } = &mut doc.root {
            attrs.insert("lang".into(), "ar-EG".into());
            attrs.insert("dir".into(), "rtl".into());
        }
        let full = lower_semantic_html(&doc, &HtmlLowerOptions::default());
        assert!(full.contains("<html lang=\"ar-EG\" dir=\"rtl\">"));
        let fragment = lower_semantic_html(
            &doc,
            &HtmlLowerOptions {
                full_document: false,
                ..HtmlLowerOptions::default()
            },
        );
        assert!(!fragment.contains("<html"));

        if let SemanticDocNode::Element { attrs, .. } = &mut doc.root {
            attrs.insert("lang".into(), "en_US".into());
            attrs.insert("dir".into(), "right-to-left".into());
        }
        let fallback = lower_semantic_html(&doc, &HtmlLowerOptions::default());
        assert!(fallback.contains("<html lang=\"en\">"));
        assert!(!fallback.contains("en_US") && !fallback.contains("right-to-left"));
    }

    #[test]
    fn native_html_image_alt_decorative_and_missing() {
        // #22028: decorative images get empty alt + aria-hidden even when
        // an alt attr is present; missing alt is empty, never "image";
        // a real alt passes through.
        let image = |attrs: BTreeMap<String, String>| SemanticDocNode::Element {
            kind: "image".into(),
            attrs,
            text: None,
            children: vec![],
        };
        let doc = SemanticDoc {
            title: "Gallery".into(),
            root: SemanticDocNode::Element {
                kind: "page".into(),
                attrs: BTreeMap::new(),
                text: None,
                children: vec![
                    image(BTreeMap::from([
                        ("src".into(), "https://example.com/a.png".into()),
                        ("alt".into(), "A cat".into()),
                    ])),
                    image(BTreeMap::from([
                        ("src".into(), "https://example.com/b.png".into()),
                        ("alt".into(), "Divider".into()),
                        ("decorative".into(), "true".into()),
                    ])),
                    image(BTreeMap::from([(
                        "src".into(),
                        "https://example.com/c.png".into(),
                    )])),
                    image(BTreeMap::from([
                        ("src".into(), "https://example.com/d.png".into()),
                        ("alt".into(), " \t ".into()),
                    ])),
                    image(BTreeMap::from([("alt".into(), "  ".into())])),
                    image(BTreeMap::from([("alt".into(), "A dog".into())])),
                ],
            },
            actions: vec![],
        };
        let html = lower_semantic_html(&doc, &HtmlLowerOptions::default());
        assert!(
            html.contains("<img src=\"https://example.com/a.png\" alt=\"A cat\">"),
            "{html}"
        );
        assert!(
            html.contains("<img src=\"https://example.com/b.png\" alt=\"\" aria-hidden=\"true\">"),
            "{html}"
        );
        assert!(
            html.contains("<img src=\"https://example.com/c.png\" alt=\"\">"),
            "{html}"
        );
        assert!(
            html.contains("<img src=\"https://example.com/d.png\" alt=\"\">"),
            "{html}"
        );
        assert!(!html.contains("alt=\"image\""), "{html}");
        // No src + no usable alt: hidden empty figure, never an
        // empty aria-label; a real alt still names the figure.
        assert!(
            html.contains("<figure aria-hidden=\"true\"></figure>"),
            "{html}"
        );
        assert!(!html.contains("aria-label=\"\""), "{html}");
        assert!(
            html.contains("<figure aria-label=\"A dog\">A dog</figure>"),
            "{html}"
        );
    }

    #[test]
    fn native_html_link_and_button_always_have_accessible_names() {
        // #22028: empty/whitespace link text and button labels left
        // controls nameless for assistive tech (WCAG 2.4.4/4.1.2).
        let el = |kind: &str, attrs: BTreeMap<String, String>, text: Option<&str>| {
            SemanticDocNode::Element {
                kind: kind.into(),
                attrs,
                text: text.map(str::to_owned),
                children: vec![],
            }
        };
        let doc = SemanticDoc {
            title: "Names".into(),
            root: SemanticDocNode::Element {
                kind: "page".into(),
                attrs: BTreeMap::new(),
                text: None,
                children: vec![
                    el(
                        "link",
                        BTreeMap::from([("to".into(), "/inbox".into())]),
                        Some("  "),
                    ),
                    el(
                        "link",
                        BTreeMap::from([
                            ("to".into(), "/settings".into()),
                            ("title".into(), "Settings".into()),
                        ]),
                        None,
                    ),
                    el(
                        "link",
                        BTreeMap::from([("to".into(), "/named".into())]),
                        Some("Named"),
                    ),
                    el("button", BTreeMap::new(), Some(" ")),
                    el(
                        "field",
                        BTreeMap::from([
                            ("name".into(), "email".into()),
                            ("label".into(), "  ".into()),
                        ]),
                        None,
                    ),
                    el("field", BTreeMap::from([("name".into(), " ".into())]), None),
                    // A whitespace-only first candidate must not shadow
                    // the real fallback behind it.
                    el(
                        "link",
                        BTreeMap::from([
                            ("to".into(), "/profile".into()),
                            ("title".into(), " ".into()),
                            ("label".into(), "Profile".into()),
                        ]),
                        None,
                    ),
                    el(
                        "field",
                        BTreeMap::from([
                            ("name".into(), " ".into()),
                            ("id".into(), "username".into()),
                        ]),
                        None,
                    ),
                    el("nav", BTreeMap::from([("title".into(), "  ".into())]), None),
                    // Control/BiDi-only names pass a trim check but
                    // escape_html strips them to nothing: they must
                    // fall through like whitespace-only ones.
                    el(
                        "link",
                        BTreeMap::from([
                            ("to".into(), "/ctrl".into()),
                            ("title".into(), "\u{202E}".into()),
                            ("label".into(), "Ctrl".into()),
                        ]),
                        Some("\u{1}"),
                    ),
                    el(
                        "button",
                        BTreeMap::from([("label".into(), "Save".into())]),
                        Some("\u{2066}"),
                    ),
                    el(
                        "field",
                        BTreeMap::from([
                            ("name".into(), "email2".into()),
                            ("label".into(), "\u{202E}\u{1}".into()),
                        ]),
                        None,
                    ),
                ],
            },
            actions: vec![
                SemanticDocAction {
                    id: "a1".into(),
                    action: "archive".into(),
                    label: "  ".into(),
                },
                SemanticDocAction {
                    id: "a2".into(),
                    action: "\u{202E}".into(),
                    label: String::new(),
                },
            ],
        };
        let html = lower_semantic_html(&doc, &HtmlLowerOptions::default());
        assert!(
            html.contains("<a href=\"/inbox\" aria-label=\"/inbox\">"),
            "{html}"
        );
        assert!(
            html.contains("<a href=\"/settings\" aria-label=\"Settings\">"),
            "{html}"
        );
        assert!(html.contains("<a href=\"/named\">Named</a>"), "{html}");
        assert!(
            html.contains("<button type=\"submit\">Submit</button>"),
            "{html}"
        );
        // Top-level action buttons fall back the same way: whitespace
        // label -> action verb; control-only verb -> id.
        assert!(
            html.contains("value=\"archive\">archive</button>"),
            "{html}"
        );
        assert!(html.contains(">a2</button>"), "{html}");
        // Whitespace-only field label/name fall back the same way.
        assert!(
            html.contains("<label for=\"id-field-email\">email: </label>"),
            "{html}"
        );
        assert!(html.contains("aria-label=\"email\""), "{html}");
        assert!(
            html.contains("<label for=\"id-field-input\">input: </label>"),
            "{html}"
        );
        assert!(
            html.contains("<a href=\"/profile\" aria-label=\"Profile\">"),
            "{html}"
        );
        assert!(
            html.contains("<label for=\"id-field-username\">username: </label>"),
            "{html}"
        );
        assert!(html.contains("<nav aria-label=\"Navigation\">"), "{html}");
        assert!(
            html.contains("<a href=\"/ctrl\" aria-label=\"Ctrl\">"),
            "{html}"
        );
        assert!(
            html.contains("<button type=\"submit\">Save</button>"),
            "{html}"
        );
        assert!(
            html.contains("<label for=\"id-field-email2\">email2: </label>"),
            "{html}"
        );
        assert!(!html.contains("aria-label=\"\""), "{html}");
    }

    #[test]
    fn native_html_link_names_distinguish_blank_and_readable_text_children() {
        let link = |to: &str, label: Option<&str>, child: &str| {
            let mut attrs = BTreeMap::from([("to".into(), to.into())]);
            if let Some(label) = label {
                attrs.insert("label".into(), label.into());
            }
            SemanticDocNode::Element {
                kind: "link".into(),
                attrs,
                text: None,
                children: vec![SemanticDocNode::Text(child.into())],
            }
        };
        let doc = SemanticDoc {
            title: "Links".into(),
            root: SemanticDocNode::Element {
                kind: "page".into(),
                attrs: BTreeMap::new(),
                text: None,
                children: vec![
                    link("/settings", Some("Settings"), " \t "),
                    link("/inbox", None, " "),
                    link("/help", Some("Override"), "Help"),
                ],
            },
            actions: vec![],
        };

        let html = lower_semantic_html(&doc, &HtmlLowerOptions::default());
        assert!(
            html.contains(r#"<a href="/settings" aria-label="Settings">"#),
            "{html}"
        );
        assert!(
            html.contains(r#"<a href="/inbox" aria-label="/inbox">"#),
            "{html}"
        );
        assert!(html.contains(r#"<a href="/help">Help</a>"#), "{html}");
    }

    #[test]
    fn native_html_meter_and_sparkline_invisible_labels_fall_back() {
        // Control/BiDi-only label/title/unit render empty once
        // escape_html strips them (#22028): the v2 kinds must fall
        // back like nav/link/button names already do, not emit an
        // empty aria-label.
        let doc = SemanticDoc {
            title: "T".into(),
            root: SemanticDocNode::Element {
                kind: "section".into(),
                attrs: BTreeMap::new(),
                text: None,
                children: vec![
                    SemanticDocNode::Element {
                        kind: "meter".into(),
                        attrs: BTreeMap::from([
                            ("label".into(), "\u{202e}\u{1}".into()),
                            ("unit".into(), "\u{2066}".into()),
                            ("min".into(), "0".into()),
                            ("value".into(), "1".into()),
                            ("max".into(), "2".into()),
                        ]),
                        text: None,
                        children: vec![],
                    },
                    SemanticDocNode::Element {
                        kind: "sparkline".into(),
                        attrs: BTreeMap::from([
                            ("title".into(), "\u{202e}".into()),
                            ("unit".into(), "\u{1}".into()),
                            ("points".into(), "1,2".into()),
                        ]),
                        text: None,
                        children: vec![],
                    },
                ],
            },
            actions: vec![],
        };
        let html = lower_semantic_html(&doc, &HtmlLowerOptions::default());
        assert!(html.contains("aria-label=\"Meter\""), "{html}");
        assert!(html.contains("Series: min"), "{html}");
        assert!(!html.contains("aria-label=\"\""), "{html}");
    }

    #[test]
    fn native_html_embed_slot_invisible_app_and_fallback_fall_back() {
        // #22028: a control/BiDi-only app id named the noscript
        // region with an empty aria-label, and a control-only
        // fallback left it blank.
        let doc = SemanticDoc {
            title: "T".into(),
            root: SemanticDocNode::Element {
                kind: "section".into(),
                attrs: BTreeMap::new(),
                text: None,
                children: vec![SemanticDocNode::Element {
                    kind: "embed-slot".into(),
                    attrs: BTreeMap::from([
                        ("kind".into(), "wasm".into()),
                        ("app".into(), "\u{202e}\u{1}".into()),
                        ("fallback".into(), "\u{2066}".into()),
                    ]),
                    text: None,
                    children: vec![],
                }],
            },
            actions: vec![],
        };
        let html = lower_semantic_html(&doc, &HtmlLowerOptions::default());
        assert!(html.contains("aria-label=\"unknown\""), "{html}");
        assert!(html.contains(">Interactive app</div>"), "{html}");
        assert!(!html.contains("aria-label=\"\""), "{html}");
    }

    #[test]
    fn native_html_table_header_cells_carry_scope() {
        // #22028: a header cell without scope leaves its column
        // unassociated for assistive tech (WCAG 1.3.1).
        let cell = |kind: &str, text: &str| SemanticDocNode::Element {
            kind: "cell".into(),
            attrs: BTreeMap::from([("kind".into(), kind.into())]),
            text: Some(text.into()),
            children: vec![],
        };
        let doc = SemanticDoc {
            title: "Scores".into(),
            root: SemanticDocNode::Element {
                kind: "table".into(),
                attrs: BTreeMap::new(),
                text: None,
                children: vec![SemanticDocNode::Element {
                    kind: "row".into(),
                    attrs: BTreeMap::new(),
                    text: None,
                    children: vec![cell("header", "Name"), cell("data", "Ada")],
                }],
            },
            actions: vec![],
        };
        let html = lower_semantic_html(&doc, &HtmlLowerOptions::default());
        assert!(html.contains("<th scope=\"col\">Name</th>"), "{html}");
        assert!(html.contains("<td>Ada</td>"), "{html}");
    }

    #[test]
    fn native_html_strips_bidi_controls_from_text_and_attributes() {
        // Every BiDi embedding/override/isolate control is removed, while
        // the surrounding visible text is preserved verbatim.
        for ch in [
            '\u{202A}', '\u{202B}', '\u{202C}', '\u{202D}', '\u{202E}', '\u{2066}', '\u{2067}',
            '\u{2068}', '\u{2069}',
        ] {
            assert_eq!(escape_html(&format!("a{ch}b")), "ab", "U+{:04X}", ch as u32);
            // The terminal/Gopher/Gemini stripper must agree (#22028).
            assert_eq!(strip_ctrl(&format!("a{ch}b")), "ab", "U+{:04X}", ch as u32);
        }
        // Ordinary directional text (Hebrew letters) is not a control and
        // must pass through untouched.
        assert_eq!(escape_html("שלום"), "שלום");
        assert_eq!(strip_ctrl("שלום"), "שלום");

        let doc = SemanticDoc {
            title: "For\u{202E}um".into(),
            root: SemanticDocNode::Element {
                kind: "page".into(),
                attrs: BTreeMap::from([("title".into(), "Gen\u{2066}eral".into())]),
                text: None,
                children: vec![SemanticDocNode::Text("Read\u{202E} Thread".into())],
            },
            actions: vec![],
        };
        let html = lower_semantic_html(&doc, &HtmlLowerOptions::default());
        assert!(html.contains("Forum"));
        assert!(html.contains("Read Thread"));
        for c in html.chars() {
            assert!(
                !('\u{202A}'..='\u{202E}').contains(&c) && !('\u{2066}'..='\u{2069}').contains(&c),
                "emitted HTML still contains BiDi control U+{:04X}",
                c as u32
            );
        }
    }

    #[test]
    fn split_emits_one_balanced_wrapper_for_both_direction_spellings() {
        for key in ["dir", "direction"] {
            let node = SemanticDocNode::Element {
                kind: "split".into(),
                attrs: BTreeMap::from([(key.into(), "v".into())]),
                text: None,
                children: vec![SemanticDocNode::Text("A & B".into())],
            };
            let mut out = String::new();
            lower_html_node(
                &node,
                &mut HtmlLowerContext::new(&HtmlLowerOptions::default()),
                &mut out,
            );
            assert_eq!(
                out,
                "<div class=\"id-split\" data-direction=\"v\">A &amp; B</div>"
            );
        }
    }

    #[test]
    fn gopher_fallback_emits_one_info_record_per_field_and_divider() {
        let doc = SemanticDoc {
            title: String::new(),
            actions: vec![],
            root: SemanticDocNode::Element {
                kind: "page".into(),
                attrs: BTreeMap::from([("title".into(), "A\tB".into())]),
                text: Some("C\r\nD".into()),
                children: vec![SemanticDocNode::Element {
                    kind: "divider".into(),
                    attrs: BTreeMap::new(),
                    text: None,
                    children: vec![],
                }],
            },
        };
        assert_eq!(
            lower_semantic_gopher(&doc, &GopherLowerOptions::default()),
            concat!(
                "i=== AB ===\tfake\t(NULL)\t0\r\n",
                "iC D\tfake\t(NULL)\t0\r\n",
                "i---\tfake\t(NULL)\t0\r\n",
                ".\r\n"
            )
        );
    }

    #[test]
    fn terminal_gopher_and_gemini_lowerings() {
        let doc = sample_doc(true);

        let plain = lower_semantic_terminal(
            &doc,
            TerminalLowerOptions {
                width: 80,
                ansi: false,
            },
        );
        assert!(!plain.text.contains('\x1b'));
        assert_eq!(plain.links, vec![(1, "/thread/1".to_owned())]);

        let gopher = lower_semantic_gopher(&doc, &GopherLowerOptions::default());
        assert!(gopher.ends_with(".\r\n"));
        assert!(gopher.contains("1Read Thread\t/thread/1\t"));

        let gemini = lower_semantic_gemini(&doc, "/forum");
        assert!(gemini.body.contains("# Forum"));
        assert!(gemini.body.contains("=> /thread/1 Read Thread"));
        assert_eq!(
            gemini.input_prompts,
            vec![(
                "/forum/input/pass".to_owned(),
                "Passphrase".to_owned(),
                true
            )]
        );
    }

    #[test]
    fn native_zero_wasm_lowering_labels_inputs_and_suppresses_wasm_embed() {
        let doc = SemanticDoc {
            title: "Sheets".into(),
            root: SemanticDocNode::Element {
                kind: "page".into(),
                attrs: BTreeMap::new(),
                text: None,
                children: vec![
                    SemanticDocNode::Element {
                        kind: "form".into(),
                        attrs: BTreeMap::from([("action".into(), "set_cell".into())]),
                        text: None,
                        children: vec![SemanticDocNode::Element {
                            kind: "field".into(),
                            attrs: BTreeMap::from([
                                ("name".into(), "cell".into()),
                                ("label".into(), "Cell".into()),
                            ]),
                            text: None,
                            children: vec![],
                        }],
                    },
                    SemanticDocNode::Element {
                        kind: "embed-slot".into(),
                        attrs: BTreeMap::from([
                            ("kind".into(), "wasm".into()),
                            ("app".into(), "chess".into()),
                            ("fallback".into(), "Chess Semantic Fallback".into()),
                        ]),
                        text: None,
                        children: vec![],
                    },
                ],
            },
            actions: vec![SemanticDocAction {
                id: "next".into(),
                action: "next".into(),
                label: "Next".into(),
            }],
        };

        let opts = HtmlLowerOptions {
            action_route: "/native/sheets".to_owned(),
            full_document: false,
            wasm_embed_script: None,
        };
        let html = lower_semantic_html(&doc, &opts);
        assert!(
            html.contains(
                "<form method=\"post\" action=\"/native/sheets\" data-action=\"set_cell\">"
            )
        );
        assert!(html.contains("<label for=\"id-field-cell\">Cell: </label><input id=\"id-field-cell\" type=\"text\" name=\"cell\" value=\"\" aria-label=\"Cell\">"));
        assert!(
            html.contains("<button type=\"submit\" name=\"action\" value=\"next\">Next</button>")
        );
        assert!(!html.contains("<input type=\"hidden\""));
        assert!(!html.contains("<roc-wasm-app"));
        assert!(!html.contains(".wasm"));
        assert!(html.contains("Chess Semantic Fallback"));
    }

    fn v2_el(
        kind: &str,
        attrs: &[(&str, &str)],
        text: Option<&str>,
        children: Vec<SemanticDocNode>,
    ) -> SemanticDocNode {
        SemanticDocNode::Element {
            kind: kind.into(),
            attrs: attrs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            text: text.map(str::to_owned),
            children,
        }
    }

    #[test]
    fn html_meter_attributes_preserve_small_ranges_without_display_rounding() {
        let doc = SemanticDoc {
            title: "Small meter values".into(),
            actions: vec![],
            root: v2_el(
                "page",
                &[],
                None,
                vec![v2_el(
                    "meter",
                    &[
                        ("label", "Signal"),
                        ("min", "0.00001"),
                        ("value", "0.00002"),
                        ("max", "0.00003"),
                        ("unit", "V"),
                    ],
                    None,
                    vec![],
                )],
            ),
        };
        let html = lower_semantic_html(&doc, &HtmlLowerOptions::default());
        assert!(html.contains(r#"<meter min="0.00001" max="0.00003" value="0.00002" aria-label="Signal" aria-valuetext="2e-5 V of 3e-5 V (50%)">"#), "{html}");
        assert!(html.contains("2e-5/3e-5 V"), "{html}");
        assert!(!html.contains("0/0"), "{html}");
    }

    fn v2_doc() -> SemanticDoc {
        SemanticDoc {
            title: "Status".into(),
            root: v2_el(
                "page",
                &[],
                None,
                vec![
                    v2_el(
                        "meter",
                        &[
                            ("label", "Disk"),
                            ("value", "3"),
                            ("max", "10"),
                            ("unit", "GB"),
                        ],
                        None,
                        vec![],
                    ),
                    v2_el("badge", &[("tone", "warning")], Some("3 stale"), vec![]),
                    v2_el("toast", &[("tone", "error")], Some("Sync failed"), vec![]),
                    v2_el(
                        "sparkline",
                        &[("title", "Load"), ("points", "1,4,2,8"), ("unit", "ms")],
                        None,
                        vec![],
                    ),
                    v2_el(
                        "tree",
                        &[("label", "Files")],
                        None,
                        vec![
                            v2_el(
                                "tree-item",
                                &[("label", "src"), ("expanded", "false")],
                                None,
                                vec![v2_el("tree-item", &[], Some("main.rs"), vec![])],
                            ),
                            v2_el("tree-item", &[("label", "README.md")], None, vec![]),
                        ],
                    ),
                ],
            ),
            actions: vec![],
        }
    }

    #[test]
    fn semantic_v2_html_is_native_and_keeps_values() {
        let html = lower_semantic_html(
            &v2_doc(),
            &HtmlLowerOptions {
                action_route: "/a".to_owned(),
                full_document: false,
                wasm_embed_script: None,
            },
        );
        assert!(
            html.contains(r#"<meter min="0" max="10" value="3" aria-label="Disk" aria-valuetext="3 GB of 10 GB (30%)">"#),
            "{html}"
        );
        assert!(html.contains("3/10 GB (30%)"), "{html}");
        assert!(
            html.contains("<span class=\"id-badge\" data-tone=\"warning\">"),
            "{html}"
        );
        assert!(
            html.contains("<div class=\"id-toast\" role=\"alert\" data-tone=\"error\">"),
            "{html}"
        );
        assert!(
            html.contains("aria-label=\"Load: min 1, max 8, last 8 ms\""),
            "{html}"
        );
        assert!(
            html.contains("points=\"0,20 33.333,11.429 66.667,17.143 100,0\""),
            "{html}"
        );
        assert!(html.contains("<tr><td>4</td><td>8</td></tr>"), "{html}");
        assert!(
            html.contains("<ul role=\"tree\" aria-label=\"Files\">"),
            "{html}"
        );
        assert!(
            html.contains("<li role=\"treeitem\"><details><summary>src</summary><ul role=\"group\"><li role=\"treeitem\">main.rs</li></ul></details></li>"),
            "{html}"
        );
        assert!(!html.contains("data-kind=\"meter\""), "{html}");
        assert!(!html.contains("<script"), "{html}");
    }

    #[test]
    fn semantic_v2_degrades_for_text_targets() {
        let doc = v2_doc();
        let plain = lower_semantic_terminal(
            &doc,
            TerminalLowerOptions {
                width: 80,
                ansi: false,
            },
        )
        .text;
        assert!(!plain.contains('\x1b'), "{plain}");
        assert!(
            plain.contains("Disk: [███░░░░░░░] 3/10 GB (30%)"),
            "{plain}"
        );
        assert!(plain.contains("[warning] 3 stale"), "{plain}");
        assert!(
            plain.contains("Load: ▁▄▂█ (min 1, max 8, last 8 ms)"),
            "{plain}"
        );
        assert!(plain.contains("1 4 2 8"), "{plain}");
        assert!(plain.contains("main.rs"), "{plain}");

        let gopher = lower_semantic_gopher(&doc, &GopherLowerOptions::default());
        assert!(gopher.is_ascii(), "{gopher}");
        assert!(
            gopher.contains("Disk: [###-------] 3/10 GB (30%)"),
            "{gopher}"
        );
        assert!(
            gopher.contains("Load: _-.# (min 1, max 8, last 8 ms)"),
            "{gopher}"
        );
        assert!(gopher.contains("README.md"), "{gopher}");
        assert!(gopher.ends_with(".\r\n"));

        let gemini = lower_semantic_gemini(&doc, "/g").body;
        assert!(gemini.contains("[error] Sync failed"), "{gemini}");
        assert!(gemini.contains("Load: ▁▄▂█"), "{gemini}");
        assert!(gemini.contains("main.rs"), "{gemini}");
    }

    #[test]
    fn html_meter_keeps_authored_units_in_accessible_value() {
        let doc = SemanticDoc {
            title: "Readings".into(),
            actions: vec![],
            root: v2_el(
                "page",
                &[],
                None,
                vec![
                    v2_el(
                        "meter",
                        &[
                            ("label", "Used"),
                            ("min", "0"),
                            ("max", "8"),
                            ("value", "2"),
                            ("unit", "A & B"),
                        ],
                        None,
                        vec![],
                    ),
                    v2_el(
                        "meter",
                        &[
                            ("label", "Count"),
                            ("min", "0"),
                            ("max", "8"),
                            ("value", "2"),
                            ("unit", " "),
                        ],
                        None,
                        vec![],
                    ),
                ],
            ),
        };
        let html = lower_semantic_html(&doc, &HtmlLowerOptions::default());
        assert!(
            html.contains(r#"aria-valuetext="2 A &amp; B of 8 A &amp; B (25%)""#),
            "{html}"
        );
        assert!(html.contains(r#"value="2" aria-label="Count">"#), "{html}");
    }

    #[test]
    fn html_sparkline_table_keeps_raw_point_values() {
        let encoded = "0.00004,-0,1.23456789,-1e308,5e-324";
        let doc = SemanticDoc {
            title: "Trend".into(),
            actions: vec![],
            root: v2_el(
                "page",
                &[],
                None,
                vec![v2_el("sparkline", &[("points", encoded)], None, vec![])],
            ),
        };
        let html = lower_semantic_html(&doc, &HtmlLowerOptions::default());
        let table = html
            .split_once("<table>")
            .unwrap()
            .1
            .split_once("</table>")
            .unwrap()
            .0;
        let expected: Vec<_> = encoded
            .split(',')
            .map(|value| value.parse::<f64>().unwrap().to_bits())
            .collect();
        let actual: Vec<_> = table
            .split("<tr><td>")
            .skip(1)
            .enumerate()
            .map(|(index, row)| {
                let (number, cell) = row.split_once("</td><td>").unwrap();
                assert_eq!(number.parse::<usize>().unwrap(), index + 1);
                cell.split_once("</td>")
                    .unwrap()
                    .0
                    .parse::<f64>()
                    .unwrap()
                    .to_bits()
            })
            .collect();
        assert_eq!(actual, expected, "{html}");
    }

    #[test]
    fn html_sparkline_disclosures_keep_their_titles_and_units() {
        let doc = SemanticDoc {
            title: "Trends".into(),
            actions: vec![],
            root: v2_el(
                "page",
                &[],
                None,
                vec![
                    v2_el(
                        "sparkline",
                        &[
                            ("title", "Requests & retries"),
                            ("unit", " ms <1 "),
                            ("points", "1,2"),
                        ],
                        None,
                        vec![],
                    ),
                    v2_el(
                        "sparkline",
                        &[("title", "Errors"), ("points", "0,1")],
                        None,
                        vec![],
                    ),
                ],
            ),
        };
        let html = lower_semantic_html(&doc, &HtmlLowerOptions::default());
        assert!(html.contains(r#"<summary>Data for Requests &amp; retries</summary><table><tr><th scope="col">#</th><th scope="col">Value (ms &lt;1)</th></tr>"#), "{html}");
        assert!(html.contains(r#"<summary>Data for Errors</summary><table><tr><th scope="col">#</th><th scope="col">Value</th></tr>"#), "{html}");
    }

    #[test]
    fn html_spatial_sources_keep_exact_coordinates_in_data_attributes() {
        let doc = SemanticDoc {
            title: "Sound".into(),
            actions: vec![],
            root: v2_el(
                "page",
                &[],
                None,
                vec![
                    v2_el(
                        "spatial-source",
                        &[
                            ("caption", "Quiet bell"),
                            ("x", "0.00004"),
                            ("y", "-0"),
                            ("z", "1.23456789"),
                        ],
                        None,
                        vec![],
                    ),
                    v2_el(
                        "spatial-source",
                        &[("caption", "No coordinates"), ("x", "12"), ("y", "10001")],
                        None,
                        vec![],
                    ),
                ],
            ),
        };
        let html = lower_semantic_html(&doc, &HtmlLowerOptions::default());
        let mut sources = html.split(r#"data-spatial-source="1""#).skip(1);
        let first = sources.next().unwrap().split_once('>').unwrap().0;
        for (axis, expected) in [("x", 0.00004_f64), ("y", -0.0_f64), ("z", 1.23456789_f64)] {
            let prefix = format!(" data-{axis}=\"");
            let (actual, _) = first
                .split_once(prefix.as_str())
                .unwrap()
                .1
                .split_once('"')
                .unwrap();
            assert_eq!(actual.parse::<f64>().unwrap().to_bits(), expected.to_bits());
        }
        let invalid = sources.next().unwrap().split_once('>').unwrap().0;
        assert!(!invalid.contains(" data-"), "{html}");
        assert!(html.contains("[Spatial: No coordinates]"), "{html}");
    }

    #[test]
    fn html_sparkline_positions_extreme_finite_values() {
        let doc = SemanticDoc {
            title: "Trend".into(),
            actions: vec![],
            root: v2_el(
                "page",
                &[],
                None,
                vec![
                    v2_el(
                        "sparkline",
                        &[("points", "-1.7e308,0,1.7e308")],
                        None,
                        vec![],
                    ),
                    v2_el("sparkline", &[("points", "3")], None, vec![]),
                ],
            ),
        };
        let html = lower_semantic_html(&doc, &HtmlLowerOptions::default());
        assert!(html.contains(r#"points="0,20 50,10 100,0""#), "{html}");
        assert!(html.contains(r#"points="50,10""#), "{html}");
        assert!(!html.contains("NaN"), "{html}");
    }

    #[test]
    fn html_tree_uses_a_readable_title_when_the_label_is_blank() {
        let item = || v2_el("tree-item", &[], Some("One"), vec![]);
        let doc = SemanticDoc {
            title: "Trees".into(),
            actions: vec![],
            root: v2_el(
                "page",
                &[],
                None,
                vec![
                    v2_el(
                        "tree",
                        &[("label", " "), ("title", "Lists & Notes")],
                        None,
                        vec![item()],
                    ),
                    v2_el(
                        "tree",
                        &[("label", "Primary"), ("title", "Alternate")],
                        None,
                        vec![item()],
                    ),
                    v2_el(
                        "tree",
                        &[("label", " "), ("title", " ")],
                        None,
                        vec![item()],
                    ),
                ],
            ),
        };
        let html = lower_semantic_html(&doc, &HtmlLowerOptions::default());
        assert!(
            html.contains(r#"<ul role="tree" aria-label="Lists &amp; Notes">"#),
            "{html}"
        );
        assert!(
            html.contains(r#"<ul role="tree" aria-label="Primary">"#),
            "{html}"
        );
        assert!(
            html.contains(r#"<ul role="tree"><li role="treeitem">One"#),
            "{html}"
        );
    }

    #[test]
    fn html_music_region_uses_the_same_readable_name_as_its_caption() {
        let doc = SemanticDoc {
            title: "Scores".into(),
            actions: vec![],
            root: v2_el(
                "page",
                &[],
                None,
                vec![
                    v2_el(
                        "music-score",
                        &[("title", " "), ("caption", "Wind & Water")],
                        None,
                        vec![],
                    ),
                    v2_el(
                        "music-score",
                        &[("title", "Evening"), ("caption", "Alternate")],
                        None,
                        vec![],
                    ),
                    v2_el(
                        "music-score",
                        &[("title", " "), ("caption", " ")],
                        None,
                        vec![],
                    ),
                ],
            ),
        };
        let html = lower_semantic_html(&doc, &HtmlLowerOptions::default());
        for name in ["Wind &amp; Water", "Evening", "Music"] {
            let expected = format!(r#"aria-label="{name}" data-music-score="1">[{name}]</div>"#);
            assert!(html.contains(&expected), "{html}");
        }
    }

    #[test]
    fn semantic_v2_audio_primitives_html_and_text_degradation() {
        let doc = SemanticDoc {
            title: "SoundStage".into(),
            root: v2_el(
                "page",
                &[],
                None,
                vec![
                    v2_el(
                        "audio-cue",
                        &[
                            ("cue", "bell-ring"),
                            ("caption", "Buoy bell"),
                            ("gain", "0.8"),
                        ],
                        None,
                        vec![],
                    ),
                    v2_el(
                        "speech-utterance",
                        &[("speaker", "Harbor\u{202e} Pilot")],
                        Some("Hold steady."),
                        vec![],
                    ),
                    v2_el(
                        "music-score",
                        &[
                            ("title", "Sea Shanty"),
                            ("format", "MIDI"),
                            ("tempo", "124"),
                        ],
                        None,
                        vec![],
                    ),
                    v2_el(
                        "ambient-loop",
                        &[("caption", "Harbor surf"), ("gain", "0.35")],
                        None,
                        vec![],
                    ),
                    v2_el(
                        "spatial-source",
                        &[("label", "Foghorn"), ("x", "-12"), ("y", "3"), ("z", "8")],
                        None,
                        vec![],
                    ),
                ],
            ),
            actions: vec![],
        };

        let html = lower_semantic_html(
            &doc,
            &HtmlLowerOptions {
                action_route: "/a".to_owned(),
                full_document: false,
                wasm_embed_script: None,
            },
        );
        assert!(html.contains(r#"class="id-audio-cue" role="status" aria-live="polite" data-audio-cue="1" data-cue="bell-ring" data-gain="0.8">[Buoy bell]</span>"#), "{html}");
        assert!(html.contains(r#"class="id-speech" role="status" aria-live="polite"><strong>Harbor Pilot: </strong>Hold steady.</p>"#), "{html}");
        assert!(html.contains(r#"class="id-music-score" role="region" aria-label="Sea Shanty" data-music-score="1" data-format="midi" data-tempo="124">[Sea Shanty (midi; 124 BPM)]</div>"#), "{html}");
        assert!(html.contains(r#"class="id-ambient-loop" role="status" data-ambient-loop="1" data-gain="0.35">[Harbor surf (loop; 35%)]</div>"#), "{html}");
        assert!(html.contains(r#"class="id-spatial-source" data-spatial-source="1" data-x="-12" data-y="3" data-z="8">[Spatial: Foghorn at -12, 3, 8]</span>"#), "{html}");
        assert!(!html.contains("<script"), "{html}");

        let plain = lower_semantic_terminal(
            &doc,
            TerminalLowerOptions {
                width: 80,
                ansi: false,
            },
        )
        .text;
        assert!(plain.contains("[Buoy bell]"), "{plain}");
        assert!(plain.contains("Harbor Pilot: Hold steady."), "{plain}");
        assert!(plain.contains("[Sea Shanty (midi; 124 BPM)]"), "{plain}");
        assert!(plain.contains("[Harbor surf (loop; 35%)]"), "{plain}");
        assert!(plain.contains("[Spatial: Foghorn at -12, 3, 8]"), "{plain}");

        let gopher = lower_semantic_gopher(&doc, &GopherLowerOptions::default());
        assert!(gopher.is_ascii(), "{gopher}");
        assert!(gopher.contains("[Sea Shanty (midi; 124 BPM)]"), "{gopher}");
        assert!(
            gopher.contains("[Spatial: Foghorn at -12, 3, 8]"),
            "{gopher}"
        );

        let gemini = lower_semantic_gemini(&doc, "/g").body;
        assert!(gemini.contains("Harbor Pilot: Hold steady."), "{gemini}");
        assert!(gemini.contains("[Harbor surf (loop; 35%)]"), "{gemini}");
    }

    #[test]
    fn rich_text_markup_lowers_across_all_targets() {
        let doc = SemanticDoc {
            title: "Markup".into(),
            actions: vec![],
            root: SemanticDocNode::Element {
                kind: "page".into(),
                attrs: BTreeMap::new(),
                text: None,
                children: vec![
                    SemanticDocNode::Element {
                        kind: "strike".into(),
                        attrs: BTreeMap::new(),
                        text: Some("old".into()),
                        children: vec![],
                    },
                    SemanticDocNode::Element {
                        kind: "mark".into(),
                        attrs: BTreeMap::new(),
                        text: Some("hot".into()),
                        children: vec![],
                    },
                    SemanticDocNode::Element {
                        kind: "dim".into(),
                        attrs: BTreeMap::from([("opacity".into(), "0.4".into())]),
                        text: Some("muted".into()),
                        children: vec![],
                    },
                ],
            },
        };

        let html = lower_semantic_html(&doc, &HtmlLowerOptions::default());
        assert!(html.contains("<del>old</del>"), "{html}");
        assert!(html.contains("<mark>hot</mark>"), "{html}");
        assert!(
            html.contains("class=\"id-dim\" style=\"opacity:0.40\""),
            "{html}"
        );

        let ansi = lower_semantic_terminal(
            &doc,
            TerminalLowerOptions {
                width: 80,
                ansi: true,
            },
        )
        .text;
        assert!(ansi.contains("\x1b[9mold\x1b[0m"), "{ansi}");
        assert!(ansi.contains("\x1b[7mhot\x1b[0m"), "{ansi}");
        assert!(ansi.contains("\x1b[2mmuted\x1b[0m"), "{ansi}");

        let plain = lower_semantic_terminal(
            &doc,
            TerminalLowerOptions {
                width: 80,
                ansi: false,
            },
        )
        .text;
        assert!(!plain.contains('\x1b'));
        assert!(plain.contains("~old~"), "{plain}");
        assert!(plain.contains("[!hot]"), "{plain}");
        assert!(plain.contains("muted"), "{plain}");

        let gopher = lower_semantic_gopher(&doc, &GopherLowerOptions::default());
        assert!(gopher.contains("~old~"), "{gopher}");
        assert!(gopher.contains("[!hot]"), "{gopher}");

        let gemini = lower_semantic_gemini(&doc, "/g").body;
        assert!(gemini.contains("~old~"), "{gemini}");
        assert!(gemini.contains("[!hot]"), "{gemini}");
    }

    #[test]
    fn semantic_table_caps_emit_hooks_and_apply_default_sort() {
        let cell = |txt: &str, header: bool| SemanticDocNode::Element {
            kind: "cell".into(),
            attrs: if header {
                BTreeMap::from([("kind".into(), "header".into())])
            } else {
                BTreeMap::new()
            },
            text: Some(txt.into()),
            children: vec![],
        };
        let row = |a: &str, b: &str, header: bool| SemanticDocNode::Element {
            kind: "row".into(),
            attrs: BTreeMap::new(),
            text: None,
            children: vec![cell(a, header), cell(b, header)],
        };
        let doc = SemanticDoc {
            title: "Scores".into(),
            actions: vec![],
            root: SemanticDocNode::Element {
                kind: "table".into(),
                attrs: BTreeMap::from([
                    ("title".into(), "Board".into()),
                    ("resizeableSortedTable".into(), "true".into()),
                    ("filterable".into(), "true".into()),
                    ("searchable".into(), "true".into()),
                    ("default-sort".into(), "Score:desc".into()),
                ]),
                text: None,
                children: vec![
                    row("Name", "Score", true),
                    row("Ada", "10", false),
                    row("Grace", "42", false),
                    row("Lin", "7", false),
                ],
            },
        };

        let html = lower_semantic_html(&doc, &HtmlLowerOptions::default());
        assert!(
            html.contains("data-table-caps=\"sortable resizable filterable searchable\""),
            "{html}"
        );
        assert!(html.contains("data-default-sort=\"Score:desc\""), "{html}");
        let pos_grace = html.find("Grace").unwrap();
        let pos_ada = html.find("Ada").unwrap();
        let pos_lin = html.find("Lin").unwrap();
        assert!(pos_grace < pos_ada && pos_ada < pos_lin, "{html}");

        let plain = lower_semantic_terminal(
            &doc,
            TerminalLowerOptions {
                width: 80,
                ansi: false,
            },
        )
        .text;
        let p_g = plain.find("Grace").unwrap();
        let p_a = plain.find("Ada").unwrap();
        let p_l = plain.find("Lin").unwrap();
        assert!(p_g < p_a && p_a < p_l, "{plain}");

        let gopher = lower_semantic_gopher(&doc, &GopherLowerOptions::default());
        assert!(gopher.find("Grace").unwrap() < gopher.find("Ada").unwrap());

        let gemini = lower_semantic_gemini(&doc, "/g").body;
        assert!(gemini.find("Grace").unwrap() < gemini.find("Ada").unwrap());
    }
}
